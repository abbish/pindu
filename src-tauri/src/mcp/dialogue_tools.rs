//! 对话练习的工具（D92 B2 / D95）：AI 老师在对话练习里交出自己的判断——用词评价、纠正卡片、值得记下的词、收尾总结，
//! 以及读、查这份素材的资料（开场消息里放不下的部分）。sidecar 不把它们直接给模型，而是由同名的本地工具转调
//! （`agent/src/tools/dialogue.ts`：记录成功、老师已经说过话时结束这一轮）。
//!
//! 和 AI 老师独立对话的工具（`tools`）分开：单独一个本机 MCP 服务（自己的端口与令牌），只有练习会话连它
//! （sidecar 里的服务名 `dialogue`，工具名 `mcp__dialogue__*`）。AI 老师拿不到这些工具，练习会话也拿不到改素材的工具。
//! 规则在 `services::dialogue_rules`（只收代码记录里对得上的）；退回时把原因交给模型，模型改了再交。
//! 结果的 `structuredContent.redlark` = `{ step, dialogue }`：`dialogue` 是更新后的练习记录，界面据此更新词卡、卡片、总结。

use crate::error::AppError;
use crate::logger::Logger;
use crate::services::dialogue::DialogueService;
use crate::services::dialogue_rules::{CardInput, HighlightInput};
use crate::types::dialogue::DialogueSession;
use rmcp::handler::server::{router::tool::ToolRouter, wrapper::Parameters};
use rmcp::model::{CallToolResult, ContentBlock, ServerCapabilities, ServerConfig};
use rmcp::{schemars, tool, tool_handler, tool_router, ErrorData, ServerHandler};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::sync::Arc;

tokio::task_local! {
    /// 这次工具调用来自哪次练习（sidecar 连接时带的请求头）
    static DIALOGUE: Option<String>;
}

fn current() -> Result<String, AppError> {
    DIALOGUE
        .try_with(|d| d.clone())
        .ok()
        .flatten()
        .ok_or_else(|| AppError::ValidationError("不在对话练习里，不能用这个工具".to_string()))
}

/// 收下：给模型的数据 + 给界面的一步与更新后的练习记录
fn done(data: Value, step: String, session: &DialogueSession) -> Result<CallToolResult, ErrorData> {
    let mut result = CallToolResult::structured(json!({
        "data": data,
        "redlark": { "step": step, "dialogue": session },
    }));
    result.content = vec![ContentBlock::text(data.to_string())];
    Ok(result)
}

/// 没收下：校验退回的（`ValidationError`）模型看到原因改了再交，界面不当成出错；
/// 其他错误（读写练习记录失败等）记日志，界面显示成出错
fn rejected(logger: &Logger, tool: &str, error: AppError) -> Result<CallToolResult, ErrorData> {
    let message = error.user_message();
    let check = matches!(error, AppError::ValidationError(_));
    if !check {
        logger.error(
            "DIALOGUE",
            &format!("练习工具 {tool} 出错"),
            Some(&error.to_string()),
        );
    }
    let mut result = CallToolResult::structured_error(json!({
        "data": { "error": message },
        "redlark": { "step": format!("没有记下：{}", message), "check": check },
    }));
    result.content = vec![ContentBlock::text(message)];
    Ok(result)
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ReviewArgs {
    /// The vocabulary word, as listed in the practice status
    pub word: String,
    /// Which of the learner's sentences (1-based, as in the practice status); leave out for the latest one that used the word
    #[serde(default)]
    pub sentence: Option<i64>,
    /// good (used correctly and naturally) / awkward (understandable but unnatural) / wrong (wrong meaning, part of speech or collocation)
    pub verdict: String,
    /// One short sentence in Chinese: what was good, or what to fix
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct FeedbackArgs {
    /// missing_word (fine answer but could have used a word from the material) / word_choice / grammar / better (more natural way to say it) / english (said it in Chinese)
    pub kind: String,
    /// Which of the learner's sentences (1-based); leave out for the latest one
    #[serde(default)]
    pub sentence: Option<i64>,
    /// The exact part of the learner's sentence to fix, copied from what they said (may be left empty for missing_word / english: the whole sentence)
    #[serde(default)]
    pub original: String,
    /// The better / correct way to say it (English)
    pub better: String,
    /// One short sentence in Chinese explaining why (only what you are sure is true)
    #[serde(default)]
    pub note: String,
    /// The vocabulary word this card is about, if any
    #[serde(default)]
    pub word: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct NewWordArgs {
    /// English word or phrase (base form) the learner needed in this conversation; not in the material's vocabulary
    pub word: String,
    /// Short Chinese meaning
    pub meaning: String,
    /// An English sentence from this conversation that uses it
    #[serde(default)]
    pub example: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct HighlightArgs {
    /// A vocabulary word the learner used well
    pub word: String,
    /// The sentence (1-based); leave out to pick the best use from the record
    #[serde(default)]
    pub sentence: Option<i64>,
    /// What was good about it (Chinese, short)
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RememberArgs {
    /// An English expression worth remembering from this conversation
    pub say: String,
    /// Short Chinese note
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct FinishArgs {
    /// One sincere sentence about how the learner did (Chinese; English is fine for adults)
    pub comment: String,
    /// Up to 5 vocabulary words the learner used well (which words were used and the sentence count are filled in from the record; a highlight must be a word the learner actually used)
    #[serde(default)]
    pub highlights: Vec<HighlightArgs>,
    /// Up to 4 expressions to remember
    #[serde(default)]
    pub remember: Vec<RememberArgs>,
    /// What to try next time (Chinese, short)
    #[serde(default)]
    pub next_time: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ReadArgs {
    /// The part number (1-based), as listed in the opening message
    pub part: i64,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SearchArgs {
    /// A word or short phrase to look for
    pub query: String,
}

#[derive(Clone)]
pub struct DialogueTools {
    pool: Arc<SqlitePool>,
    logger: Arc<Logger>,
    tool_router: ToolRouter<Self>,
}

#[tool_router]
impl DialogueTools {
    pub fn new(pool: Arc<SqlitePool>, logger: Arc<Logger>) -> Self {
        Self {
            pool,
            logger,
            tool_router: Self::tool_router(),
        }
    }

    fn service(&self) -> DialogueService {
        DialogueService::new(self.pool.clone(), self.logger.clone())
    }

    #[tool(
        description = "The current practice status: which vocabulary words the learner has used (counted by the app, inflected forms included), which priority words are still unused, your reviews so far, and how many sentences. The same status is attached to every learner message; call this only if you need it again.",
        annotations(read_only_hint = true)
    )]
    async fn practice_status(&self) -> Result<CallToolResult, ErrorData> {
        let result = async {
            let id = current()?;
            self.service().status(&id).await
        }
        .await;
        match result {
            Ok((text, session)) => done(json!(text), "看了练习进度".to_string(), &session),
            Err(e) => rejected(&self.logger, "practice_status", e),
        }
    }

    #[tool(
        description = "Read one part of the practice material (text, subtitles, questions, vocabulary list...) by its number, as listed in the opening message.",
        annotations(read_only_hint = true)
    )]
    async fn read_material(
        &self,
        Parameters(args): Parameters<ReadArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let result = async {
            let id = current()?;
            let text = self.service().read_material(&id, args.part).await?;
            let session = self.service().status(&id).await?.1;
            Ok::<_, AppError>((text, session))
        }
        .await;
        match result {
            Ok((text, session)) => done(
                json!(text),
                format!("读了资料第 {} 部分", args.part),
                &session,
            ),
            Err(e) => rejected(&self.logger, "read_material", e),
        }
    }

    #[tool(
        description = "Find lines in the practice material (all parts, vocabulary included) that contain a word or phrase, case-insensitive.",
        annotations(read_only_hint = true)
    )]
    async fn search_material(
        &self,
        Parameters(args): Parameters<SearchArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let result = async {
            let id = current()?;
            let text = self.service().search_material(&id, &args.query).await?;
            let session = self.service().status(&id).await?.1;
            Ok::<_, AppError>((text, session))
        }
        .await;
        match result {
            Ok((text, session)) => done(
                json!(text),
                format!("查了资料：{}", args.query.trim()),
                &session,
            ),
            Err(e) => rejected(&self.logger, "search_material", e),
        }
    }

    #[tool(
        description = "Record your judgement of how the learner used a word from the material's vocabulary in one of their sentences (only words the practice status says they used). Call it when such a word is used, at least the first time each word is used and whenever the use is wrong or awkward. This is only a record: tell the learner out loud how they did.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn review_word_use(
        &self,
        Parameters(args): Parameters<ReviewArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let result = async {
            let id = current()?;
            self.service()
                .review_word(
                    &id,
                    &args.word,
                    args.sentence,
                    args.verdict.trim(),
                    &args.note,
                )
                .await
        }
        .await;
        match result {
            Ok((text, session)) => done(json!(text), format!("评价了用词：{text}"), &session),
            Err(e) => rejected(&self.logger, "review_word_use", e),
        }
    }

    #[tool(
        description = "Record a correction the learner can review in the summary after the call (they only hear you during the call). Use it sparingly, only for the most useful points (a conversation usually has no more than 5-6): a fine answer that could have used a word from the material (missing_word), a wrong word or grammar point, a more natural expression, or something said in Chinese. Still correct the learner out loud in your reply; this is the written record.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn give_feedback(
        &self,
        Parameters(args): Parameters<FeedbackArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let result = async {
            let id = current()?;
            self.service()
                .add_card(
                    &id,
                    &CardInput {
                        kind: args.kind.trim(),
                        index: args.sentence,
                        original: &args.original,
                        better: &args.better,
                        note: &args.note,
                        word: args.word.as_deref(),
                    },
                )
                .await
        }
        .await;
        match result {
            Ok((card, session)) => done(
                json!(card),
                format!("留了一张卡片：{}", card.better),
                &session,
            ),
            Err(e) => rejected(&self.logger, "give_feedback", e),
        }
    }

    #[tool(
        description = "Mark a new word or phrase (not in the material's vocabulary) that the learner needed or asked about in this conversation and is worth remembering. After the practice the learner can choose to add it to a word book. At most 10.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn note_new_word(
        &self,
        Parameters(args): Parameters<NewWordArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let result = async {
            let id = current()?;
            self.service()
                .note_word(&id, &args.word, &args.meaning, &args.example)
                .await
        }
        .await;
        match result {
            Ok((word, session)) => done(
                json!(word),
                format!("记下了一个词：{}", word.word),
                &session,
            ),
            Err(e) => rejected(&self.logger, "note_new_word", e),
        }
    }

    #[tool(
        description = "Wrap up the practice when its purpose is reached (or the learner is tired / stuck / the scene has ended): submit the summary shown to the learner after the call. Which words were used and the sentence count are filled in by the app. When you decide to wrap up, say a short, warm goodbye first (the call ends after it), then call this; when the learner has hung up and asks for the summary, just call this without saying anything else.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn finish_practice(
        &self,
        Parameters(args): Parameters<FinishArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let highlights: Vec<HighlightInput> = args
            .highlights
            .iter()
            .map(|h| HighlightInput {
                word: &h.word,
                index: h.sentence,
                note: &h.note,
            })
            .collect();
        let remember: Vec<(String, String)> = args
            .remember
            .iter()
            .map(|r| (r.say.clone(), r.note.clone()))
            .collect();
        let result = async {
            let id = current()?;
            self.service()
                .finish(&id, &args.comment, &highlights, &remember, &args.next_time)
                .await
        }
        .await;
        match result {
            Ok((summary, session)) => done(
                {
                    // 收下了哪些亮点；没收下的告诉模型原因（不是素材里的词，或记录里没有学生用过它）
                    let ignored: Vec<Value> = args
                        .highlights
                        .iter()
                        .filter(|h| {
                            !summary
                                .highlights
                                .iter()
                                .any(|k| k.word.to_lowercase() == h.word.trim().to_lowercase())
                        })
                        .map(|h| json!({ "word": h.word, "reason": "not a vocabulary word the learner used correctly in this practice (or a duplicate / over the limit)" }))
                        .collect();
                    json!({
                        "used": summary.used,
                        "unused": summary.unused,
                        "sentences": summary.sentences,
                        "highlights": summary.highlights.iter().map(|h| json!({ "word": h.word, "sentence": h.sentence })).collect::<Vec<_>>(),
                        "ignoredHighlights": ignored,
                        "remember": summary.remember.len(),
                    })
                },
                "写好了这次练习的小结".to_string(),
                &session,
            ),
            Err(e) => rejected(&self.logger, "finish_practice", e),
        }
    }
}

impl DialogueTools {
    /// 给模型的工具清单：展开嵌套 schema 的引用（总结里的列表）
    fn listed(&self) -> Vec<rmcp::model::Tool> {
        self.tool_router
            .list_all()
            .into_iter()
            .map(crate::mcp::schema::inline_refs)
            .collect()
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for DialogueTools {
    async fn list_tools(
        &self,
        _request: Option<rmcp::model::PaginatedRequestParams>,
        _context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<rmcp::model::ListToolsResult, ErrorData> {
        Ok(rmcp::model::ListToolsResult::with_all_items(self.listed()))
    }

    async fn call_tool(
        &self,
        request: rmcp::model::CallToolRequestParams,
        context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<rmcp::model::CallToolResponse, ErrorData> {
        let dialogue = context
            .extensions
            .get::<axum::http::request::Parts>()
            .and_then(|p| p.headers.get("x-pindu-conversation"))
            .and_then(|v| v.to_str().ok())
            .filter(|v| !v.is_empty())
            .map(str::to_string);
        let call = rmcp::handler::server::tool::ToolCallContext::new(self, request, context);
        DIALOGUE.scope(dialogue, self.tool_router.call(call)).await
    }

    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_instructions(
            "拼读的对话练习：记下 AI 老师对学生用词的评价、纠正卡片、值得记下的词与收尾总结，读、查这份素材的资料（只写这次练习的记录，不改学生的素材）。",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 参数里没有 `$ref`（pi 只认展开的 schema）；七个工具都在（与 sidecar 的本地工具 `DIALOGUE_PRACTICE_TOOLS` 一一对应）
    #[tokio::test]
    async fn tools_are_listed_with_inlined_schemas() {
        let tools = DialogueTools {
            pool: Arc::new(SqlitePool::connect_lazy("sqlite::memory:").unwrap()),
            logger: crate::test_support::test_logger(),
            tool_router: DialogueTools::tool_router(),
        }
        .listed();
        let mut names: Vec<&str> = tools.iter().map(|t| t.name.as_ref()).collect();
        names.sort();
        assert_eq!(
            names,
            [
                "finish_practice",
                "give_feedback",
                "note_new_word",
                "practice_status",
                "read_material",
                "review_word_use",
                "search_material"
            ]
        );
        for tool in &tools {
            let text = serde_json::to_string(&*tool.input_schema).unwrap();
            assert!(
                !text.contains("$ref") && !text.contains("$defs"),
                "{}: {text}",
                tool.name
            );
        }
    }
}
