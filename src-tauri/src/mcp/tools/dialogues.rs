//! 对话练习（D92 / D95）：AI 老师查学习者的对话练习记录、读一次练习的小结、按学习情况建议去做对话练习。
//! 练习本身在通话页面里进行（`open_page` 的 `dialogue_practice`）；这里只读，不启动练习。

use super::*;
use crate::services::dialogue::{focus_of, DialogueService};
use crate::types::dialogue::DialogueSession;

/// 对话练习能用的素材种类
const KINDS: [&str; 5] = ["word_book", "passage", "video", "exam", "plan"];

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct DialogueRecordsArgs {
    /// word_book / passage (passage or scene clip) / video / exam / plan; leave out for all materials
    #[serde(default)]
    pub kind: Option<String>,
    /// The material's id (with kind): only this material's practices
    #[serde(default)]
    pub ref_id: Option<i64>,
    /// How many, newest first (default 10, at most 50)
    #[serde(default)]
    pub limit: Option<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct DialogueIdArgs {
    /// The practice id (from dialogue_records)
    pub dialogue_id: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SuggestDialogueArgs {
    /// word_book / passage / video / exam / plan
    pub kind: String,
    /// The material's id
    pub ref_id: i64,
}

fn kind_of(kind: Option<&str>) -> Result<Option<&str>, AppError> {
    match kind.map(str::trim).filter(|k| !k.is_empty()) {
        None => Ok(None),
        Some(k) if KINDS.contains(&k) => Ok(Some(k)),
        Some(k) => Err(AppError::ValidationError(format!(
            "没有「{k}」这种素材：kind 是 {} 之一",
            KINDS.join(" / ")
        ))),
    }
}

/// 用上的词（素材里的词，按记录）、优先练却没用上的词
fn words_of(record: &DialogueSession) -> (Vec<String>, Vec<String>) {
    let used: Vec<String> = record
        .targets
        .iter()
        .filter(|t| record.uses.iter().any(|u| u.word == t.word))
        .map(|t| t.word.clone())
        .collect();
    let unused = focus_of(&record.targets)
        .into_iter()
        .filter(|t| !used.contains(&t.word))
        .map(|t| t.word.clone())
        .collect();
    (used, unused)
}

fn brief(record: &DialogueSession) -> Value {
    let (used, unused) = words_of(record);
    json!({
        "dialogueId": record.id,
        "date": crate::time::local_date_of(&record.started_at).map(crate::time::format_date),
        "kind": record.kind,
        "refId": record.ref_id,
        "title": record.title,
        "sentences": record.sentences,
        "activeMinutes": (record.active_ms as f64 / 60_000.0 * 10.0).round() / 10.0,
        "vocabularySize": record.targets.len(),
        "usedWords": used,
        "unusedPriorityWords": unused,
        // active 还在进行 / completed 已结束；没有小结的可以在通话页面补
        "status": record.status,
        "hasSummary": record.summary.is_some(),
    })
}

impl PinduTools {
    fn dialogues(&self) -> DialogueService {
        DialogueService::new(self.pool(), self.logger())
    }
}

#[tool_router(router = dialogues_router, vis = "pub(super)")]
impl PinduTools {
    #[tool(
        description = "The learner's voice-call dialogue practices with the AI teacher (newest first): date, material, how many sentences they said, which of the material's words they used, which priority words they did not use, status, and whether there is a summary. Filter by material with kind + ref_id. Use it when the learner asks how their speaking practice went, or before suggesting the next one.",
        annotations(read_only_hint = true)
    )]
    async fn dialogue_records(
        &self,
        Parameters(args): Parameters<DialogueRecordsArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let result = async {
            let kind = kind_of(args.kind.as_deref())?;
            self.dialogues()
                .records(kind, args.ref_id, args.limit.unwrap_or(10))
                .await
        }
        .await;
        match result {
            Ok(records) => {
                let step = if records.is_empty() {
                    "看了对话练习记录：还没有".to_string()
                } else {
                    format!("看了对话练习记录：{} 次", records.len())
                };
                done(
                    json!(records.iter().map(brief).collect::<Vec<_>>()),
                    step,
                    None,
                )
            }
            Err(e) => failed("没能查看对话练习记录", e),
        }
    }

    #[tool(
        description = "One dialogue practice in full: the summary (comment, expressions used well, expressions to remember, what to try next), correction cards (what the learner said and the better way), new words worth remembering (not in the material; you can add them to a word book with add_words if the learner wants), and the words used. Use it to go over a practice with the learner.",
        annotations(read_only_hint = true)
    )]
    async fn dialogue_summary(
        &self,
        Parameters(args): Parameters<DialogueIdArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match self.dialogues().get(args.dialogue_id.trim()).await {
            Ok(record) => {
                let mut data = brief(&record);
                data["summary"] = json!(record.summary.as_ref().map(|s| json!({
                    "comment": s.comment,
                    "highlights": s.highlights.iter().map(|h| json!({ "word": h.word, "sentence": h.sentence, "note": h.note })).collect::<Vec<_>>(),
                    "remember": s.remember.iter().map(|r| json!({ "say": r.say, "note": r.note })).collect::<Vec<_>>(),
                    "nextTime": s.next_time,
                })));
                data["corrections"] = json!(record
                    .cards
                    .iter()
                    .map(|c| json!({ "kind": c.kind, "said": c.original, "better": c.better, "note": c.note, "word": c.word }))
                    .collect::<Vec<_>>());
                data["newWords"] = json!(record
                    .new_words
                    .iter()
                    .map(|w| json!({ "word": w.word, "meaning": w.meaning, "example": w.example }))
                    .collect::<Vec<_>>());
                done(
                    data,
                    format!("看了对话练习《{}》的小结", record.title),
                    None,
                )
            }
            Err(e) => failed("没能查看这次对话练习", e),
        }
    }

    #[tool(
        description = "Before suggesting a dialogue practice on a material: whether it can be practised (a word book needs words, an exam needs questions, a video needs subtitles), the words the practice would focus on (picked from the learner's records the same way the practice does: often misspelt, not yet remembered, not practised, then mastered), the material's vocabulary size and the latest practices on it. Then offer it and open_page dialogue_practice (kind + id) when the learner agrees.",
        annotations(read_only_hint = true)
    )]
    async fn suggest_dialogue(
        &self,
        Parameters(args): Parameters<SuggestDialogueArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let result = async {
            let kind = kind_of(Some(&args.kind))?.ok_or_else(|| {
                AppError::ValidationError(format!("kind 是 {} 之一", KINDS.join(" / ")))
            })?;
            self.dialogues().prepare(kind, args.ref_id).await
        }
        .await;
        match result {
            Ok(p) => {
                let focus: Vec<Value> = p
                    .candidates
                    .iter()
                    .filter(|t| p.defaults.contains(&t.word))
                    .map(|t| json!({ "word": t.word, "meaning": t.meaning, "status": t.status }))
                    .collect();
                let data = json!({
                    "kind": p.kind,
                    "refId": p.ref_id,
                    "material": format!("{}《{}》", p.kind_label, p.title),
                    "canPractise": true,
                    "vocabularySize": p.candidates.len(),
                    "priorityWords": focus,
                    "recentPractices": p.recent.iter().map(brief).collect::<Vec<_>>(),
                    "open": { "target": "dialogue_practice", "kind": p.kind, "id": p.ref_id },
                });
                done(data, format!("看了《{}》能怎么做对话练习", p.title), None)
            }
            // 素材不能练（没有词 / 题 / 字幕）：照常交回原因，AI 老师据此说明
            Err(AppError::ValidationError(m)) => done(
                json!({ "canPractise": false, "reason": m }),
                format!("这份素材现在还不能做对话练习：{m}"),
                None,
            ),
            Err(e) => failed("没能查看这份素材", e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_are_checked() {
        assert_eq!(kind_of(None).unwrap(), None);
        assert_eq!(kind_of(Some(" ")).unwrap(), None);
        assert_eq!(kind_of(Some("plan")).unwrap(), Some("plan"));
        assert!(kind_of(Some("tag")).is_err());
    }
}
