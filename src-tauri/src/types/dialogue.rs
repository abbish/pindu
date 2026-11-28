//! 对话练习（D92）：学生用素材里的词跟 AI 老师对话

use crate::types::common::Id;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 这次练习的一个目标词
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DialogueTarget {
    pub word: String,
    /// 中文释义（可能为空）
    #[serde(default)]
    pub meaning: String,
    /// 词组在素材里的写法（按它优先匹配）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forms: Vec<String>,
    /// 学生对这个词的情况：new 没练过 / weak 还没记牢 / trouble 拼写常错 / mastered 已经掌握
    pub status: String,
    /// 一句例句（给 AI 参考，可能为空）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub example: String,
}

/// 学生用到一个目标词（代码匹配写入；verdict / note 由 AI 的用词评价补上）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DialogueUse {
    pub word: String,
    /// 学生写下的形式（reserved、picked it up）
    pub form: String,
    /// 学生的这句话
    pub sentence: String,
    /// 第几句（从 1 开始）
    pub index: i64,
    pub at: String,
    /// good 用对 / awkward 不太自然 / wrong 用错（AI 评价前为空）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verdict: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// 开始一次对话练习
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartDialogueRequest {
    /// passage 短文或场景片段 / word_book 词汇本
    pub kind: String,
    pub ref_id: Id,
    /// 学生选定的目标词（空 = 按学习情况自动挑）
    #[serde(default)]
    pub words: Vec<String>,
    /// auto / roleplay / chat（空 = auto）
    #[serde(default)]
    pub mode: Option<String>,
}

/// 学生说一句
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DialogueSendRequest {
    pub dialogue_id: String,
    /// 学生说的话（action 不为空时不用填）
    #[serde(default)]
    pub message: String,
    /// 学生点的按钮：hint「给我提示」/ finish「结束」；发给 AI 一句固定的请求，不算学生说的一句
    #[serde(default)]
    pub action: Option<String>,
}

/// 开始前的准备：素材名、候选词（含学习情况）、默认挑的词、这个素材最近的练习（有没结束的可以接着练）
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DialoguePreparation {
    pub kind: String,
    pub ref_id: Id,
    /// 短文 / 场景片段 / 词汇本
    pub kind_label: String,
    pub title: String,
    pub candidates: Vec<DialogueTarget>,
    /// 按学习情况默认挑的词
    pub defaults: Vec<String>,
    /// 最近的练习（新的在前，最多 5 次）
    pub recent: Vec<DialogueSession>,
}

/// 回答 AI 老师的提问（ask_user 等，pi extension_ui_response）
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DialogueUiAnswer {
    pub dialogue_id: String,
    pub request_id: String,
    pub value: Option<String>,
    #[serde(default)]
    pub cancelled: bool,
}

/// 一次对话练习（记录 + 用词情况）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DialogueSession {
    pub id: String,
    pub kind: String,
    pub ref_id: Id,
    pub title: String,
    pub mode: String,
    pub targets: Vec<DialogueTarget>,
    pub uses: Vec<DialogueUse>,
    pub sentences: i64,
    /// 学生说的每一句
    pub lines: Vec<DialogueLine>,
    pub cards: Vec<DialogueCard>,
    pub new_words: Vec<DialogueNewWord>,
    pub summary: Option<DialogueSummary>,
    pub active_ms: i64,
    pub status: String,
    pub started_at: String,
    pub updated_at: String,
    pub completed_at: Option<String>,
}

/// 学生说的一句
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DialogueLine {
    /// 第几句（从 1 开始）
    pub index: i64,
    pub text: String,
    pub at: String,
}

/// AI 老师留下的纠正卡片（`give_feedback`）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DialogueCard {
    /// missing_word 没用上目标词 / word_choice 用词 / grammar 语法 / better 更地道的说法 / english 用英语说
    pub kind: String,
    /// 针对学生的第几句
    pub index: i64,
    /// 学生原话里的那一段（missing_word / english 可以是整句）
    pub original: String,
    /// 更好的说法
    pub better: String,
    /// 一句中文说明
    pub note: String,
    /// 涉及的目标词（可能为空）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub word: Option<String>,
    pub at: String,
}

/// AI 老师标出的值得记下的词（不是这次的目标词；总结里由学生自己决定要不要加进词汇本）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DialogueNewWord {
    pub word: String,
    pub meaning: String,
    /// 对话里用到它的一句（英文）
    #[serde(default)]
    pub example: String,
}

/// 收尾总结的一条「用得好的」：哪个词、哪一句（代码核对过）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DialogueHighlight {
    pub word: String,
    pub index: i64,
    pub sentence: String,
    /// 好在哪（中文，可能为空）
    #[serde(default)]
    pub note: String,
}

/// 要记住的说法
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DialogueRemember {
    pub say: String,
    #[serde(default)]
    pub note: String,
}

/// 收尾总结（`finish_practice`）：AI 写评价与要记住的；用上 / 没用上的词、句数由代码算
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DialogueSummary {
    /// 一句整体评价（中文）
    pub comment: String,
    pub highlights: Vec<DialogueHighlight>,
    pub remember: Vec<DialogueRemember>,
    /// 下次可以试试（中文，可能为空）
    #[serde(default)]
    pub next_time: String,
    /// 用上的目标词（代码按记录算）
    pub used: Vec<String>,
    /// 用对了的（AI 评价为 good 的）
    pub used_well: Vec<String>,
    /// 没用上的
    pub unused: Vec<String>,
    pub sentences: i64,
}

/// 打开一次对话练习：记录 + pi 的消息 + 正在进行的现状（与 AI 老师对话同一套，界面按序号接着补事件）
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DialogueOpened {
    pub session: DialogueSession,
    pub messages: Value,
    pub running: bool,
    pub pending_asks: Vec<Value>,
    pub seq: u64,
    pub replay: Vec<Value>,
}
