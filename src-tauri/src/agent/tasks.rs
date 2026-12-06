//! agent 任务：提示词 + 工具白名单 + 结果解析（docs/agent-harness/DESIGN.md §5）。
//!
//! 原则（DECISIONS D05）：确定性部分由代码完成，模型只做判断与标注；结构化结果经 `submit_*` 工具交付。

use super::config::{prepare_launch, AgentPaths, AgentTask, SessionMode, TaskWorkspace};
use super::follow_up;
use super::protocol::AgentEvent;
use super::run_log::RunLog;
use super::session::AgentProcess;
use crate::error::{AppError, AppResult};
use crate::logger::Logger;
use crate::prompts::{self, MessageTemplate, PromptProfile, PromptTask};
use crate::services::passage_rules::{self, GeneratedPassage, GeneratedQuestionSet};
use crate::services::study_planning::{PlanWord, WordAssessment};
use crate::types::ai_model::AIModelConfig;
use crate::types::passage::{PassagePlan, PassageSentence, PassageTargetWord, QuestionSetSpec};
use crate::types::word_analysis::{ExtractedWord, PhonicsWord, WordExtractionResult};
use crate::types::wordbook::{ChatTurn, Word, WordExample};
use serde_json::Value;
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// 重点模式排除的基础功能词（与旧提示词的过滤清单一致）
pub const FOCUS_STOPWORDS: &[&str] = &[
    "a", "an", "the", "i", "you", "he", "she", "it", "we", "they", "me", "him", "her", "us",
    "them", "am", "is", "are", "was", "were", "be", "been", "being", "do", "does", "did", "have",
    "has", "had", "will", "would", "can", "could", "should", "shall", "may", "might", "must", "in",
    "on", "at", "to", "for", "of", "with", "by", "from", "up", "out", "off", "over", "under",
    "and", "or", "but", "so", "if", "when", "then", "than", "as", "not", "no", "yes", "very",
    "too", "also", "only", "just", "now", "here", "there", "one", "two", "three", "four", "five",
    "six", "seven", "eight", "nine", "ten",
];

pub fn extract_words_task(profile: &PromptProfile, mode: &str) -> AgentTask {
    let rules = prompts::extract_mode_rules(mode, FOCUS_STOPWORDS);
    AgentTask {
        name: "extract-words",
        system_prompt: prompts::system_prompt(
            PromptTask::Extract,
            profile,
            &[("mode_rules", &rules)],
        ),
        tools: &["tokenize_text", "submit_words"],
        default_thinking: "low",
    }
}

/// 把 `submit_words` 的参数转成结果：只保留原文中真实出现的词，频率以确定性分词为准，重点模式再次过滤功能词
pub fn words_from_submission(details: &Value, text: &str, mode: &str) -> Vec<ExtractedWord> {
    // 原文中以全小写出现过的词（用于判断模型给出的首字母大写是否可信）
    let lowercase_in_text: HashSet<String> = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty() && w.chars().all(|c| c.is_ascii_lowercase()))
        .map(str::to_string)
        .collect();
    let mut seen = HashSet::new();
    let mut words = Vec::new();
    for item in details
        .get("words")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(word) = item.get("word").and_then(Value::as_str) else {
            continue;
        };
        let normalized = crate::types::wordbook::normalize_vocab(word);
        let key = normalized.to_lowercase();
        // 原文里出现过才保留（防止模型编造），频率为出现次数：单词按词形库认各种形式（ran 算 run），
        // 词组按 AI 标注的写法（uses，核对过的）或连着出现（D45 / D47）
        let tokens: Vec<&str> = crate::services::passage_rules::words_of(text).collect();
        let frequency = if crate::services::passage_rules::is_phrase(&key) {
            if !crate::services::passage_rules::valid_vocab(&key) {
                continue;
            }
            let uses: Vec<Value> = item
                .get("uses")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|t| serde_json::json!({ "phrase": key, "text": t }))
                .collect();
            let forms = crate::services::passage_rules::annotated_forms(&uses, text, &key);
            crate::lemma::phrase_spans(&tokens, &key, &forms).len() as i32
        } else {
            tokens
                .iter()
                .filter(|t| crate::lemma::is_form_of(t, &key))
                .count() as i32
        };
        if frequency == 0 {
            continue;
        }
        if mode == "focus" && FOCUS_STOPWORDS.contains(&key.as_str()) {
            continue;
        }
        if !seen.insert(key.clone()) {
            continue;
        }
        let text_field = |name: &str| {
            item.get(name)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };
        words.push(ExtractedWord {
            word: if crate::services::passage_rules::is_phrase(&key) {
                key.clone()
            } else {
                display_form(word.trim(), &key, &lowercase_in_text)
            },
            frequency,
            part_of_speech: text_field("pos"),
            meaning: text_field("translation"),
        });
    }
    words
}

/// 展示形式：模型给出首字母大写（专有名词，如 Tom、Sunday），且原文中从未以小写出现时保留；其余一律小写
fn display_form(submitted: &str, key: &str, lowercase_in_text: &HashSet<String>) -> String {
    let mut chars = submitted.chars();
    let capitalized = matches!(chars.next(), Some(c) if c.is_ascii_uppercase())
        && chars.all(|c| c.is_ascii_lowercase());
    if capitalized && submitted.to_lowercase() == key && !lowercase_in_text.contains(key) {
        submitted.to_string()
    } else {
        key.to_string()
    }
}

/// 一次性任务的运行结果：本轮汇总 + 用量统计（`get_session_stats` 的 data）
pub struct TaskRun {
    pub outcome: super::protocol::RunOutcome,
    pub stats: Value,
    pub elapsed: Duration,
}

/// 启动一次性 sidecar → 发送一条消息 → 等本轮结束 → 取用量 → 关闭并清理。
/// `on_event` 收到每个事件（用于进度）；模型以错误结束时返回 `ExternalServiceError`。
pub async fn run_task(
    paths: &AgentPaths,
    task: &AgentTask,
    model: &AIModelConfig,
    message: &str,
    logger: &Logger,
    on_event: impl FnMut(&super::protocol::AgentEvent),
) -> AppResult<TaskRun> {
    run_task_cancellable(paths, task, model, message, logger, || false, on_event).await
}

/// 同 `run_task`，可由 `cancelled()` 中止（如规划页的“取消”）。
/// 等待上限统一取「设置 → AI 任务」（`agent_settings::task_timeout`）
#[allow(clippy::too_many_arguments)]
pub async fn run_task_cancellable(
    paths: &AgentPaths,
    task: &AgentTask,
    model: &AIModelConfig,
    message: &str,
    logger: &Logger,
    cancelled: impl Fn() -> bool,
    on_event: impl FnMut(&super::protocol::AgentEvent),
) -> AppResult<TaskRun> {
    run_task_in(
        paths, task, model, message, logger, None, cancelled, on_event,
    )
    .await
}

/// 同 `run_task_cancellable`，可在指定的工作目录里运行（带 skills 与额外环境变量，素材阅读等需要读文件的任务用）
#[allow(clippy::too_many_arguments)]
pub async fn run_task_in(
    paths: &AgentPaths,
    task: &AgentTask,
    model: &AIModelConfig,
    message: &str,
    logger: &Logger,
    workspace: Option<&TaskWorkspace>,
    cancelled: impl Fn() -> bool,
    mut on_event: impl FnMut(&super::protocol::AgentEvent),
) -> AppResult<TaskRun> {
    let started = Instant::now();
    let log = RunLog::start(logger, task, model, message);
    let launch = prepare_launch(paths, task, model, SessionMode::Ephemeral, workspace)
        .inspect_err(|e| log.failed(e, ""))?;
    let mut process = match AgentProcess::spawn(launch).await {
        Ok(p) => p,
        Err(e) => {
            log.failed(&e, "");
            return Err(e);
        }
    };
    let run = process
        .connection
        .prompt_cancellable(
            message,
            crate::services::agent_settings::task_timeout(),
            cancelled,
            |event| {
                log.event(event);
                on_event(event);
            },
        )
        .await;
    let stats = process
        .connection
        .request("get_session_stats", Value::Null)
        .await
        .unwrap_or(Value::Null);
    let stderr = process.stderr_tail();
    process.shutdown().await;

    let outcome = run.inspect_err(|e| log.failed(e, &stderr))?;
    log.finished(&outcome, &stats);
    if let Some(error) = &outcome.error {
        return Err(AppError::ExternalServiceError(format!(
            "AI 服务返回错误：{}",
            error
        )));
    }
    Ok(TaskRun {
        outcome,
        stats,
        elapsed: started.elapsed(),
    })
}

/// 通过 agent 提词
#[allow(clippy::too_many_arguments)]
pub async fn extract_words(
    paths: &AgentPaths,
    model: &AIModelConfig,
    profile: &PromptProfile,
    scene: &str,
    text: &str,
    mode: &str,
    known_tags: &[String],
    logger: &Logger,
) -> AppResult<WordExtractionResult> {
    let TaskRun {
        outcome,
        stats,
        elapsed,
    } = run_task(
        paths,
        &extract_words_task(profile, mode),
        model,
        &prompts::message(
            MessageTemplate::ExtractWords,
            &[
                ("scene", scene),
                ("text", text),
                ("tags", &known_tags.join("、")),
            ],
        ),
        logger,
        |_| {},
    )
    .await?;
    let submission = outcome
        .last_successful_call("submit_words")
        .ok_or_else(|| AppError::ExternalServiceError("没有得到单词，请再试一次".to_string()))?;

    let words = words_from_submission(&submission.details, text, mode);
    let tags = crate::services::tag::tags_from_submission(&submission.details);
    logger.info(
        "AGENT",
        &format!(
            "extract-words 完成：model={} mode={} words={} 用时 {:.1}s tokens={} cost={} retries={}",
            model.model_id,
            mode,
            words.len(),
            elapsed.as_secs_f64(),
            stats["tokens"]["total"],
            stats["cost"],
            outcome.retries
        ),
    );
    let count = words.len();
    Ok(WordExtractionResult {
        words,
        total_count: count,
        unique_count: count,
        tags,
    })
}

pub fn generate_words_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "generate-words",
        system_prompt: prompts::system_prompt(PromptTask::Generate, profile, &[]),
        tools: &["submit_generated_words"],
        default_thinking: "low",
    }
}

/// 按意图生成单词允许的数量范围
pub const GENERATE_COUNT_RANGE: std::ops::RangeInclusive<usize> = 5..=100;

/// `submit_generated_words` 参数 → 候选单词：只接受单个英文单词（字母，可含连字符 / 撇号，2–30 字），
/// 忽略大小写去重、跳过已有单词，最多 `limit` 个；频率记为 1（不是从原文统计的）。
pub fn generated_from_submission(
    details: &Value,
    existing: &HashSet<String>,
    limit: usize,
) -> Vec<ExtractedWord> {
    let mut seen = HashSet::new();
    let mut words = Vec::new();
    for item in details
        .get("words")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if words.len() >= limit {
            break;
        }
        let Some(word) = item.get("word").and_then(Value::as_str).map(str::trim) else {
            continue;
        };
        // 单词或词组（D45）
        let normalized = crate::types::wordbook::normalize_vocab(word);
        let word = normalized.as_str();
        let valid = crate::services::passage_rules::valid_vocab(word);
        let key = word.to_lowercase();
        if !valid || existing.contains(&key) || !seen.insert(key) {
            continue;
        }
        let text_field = |name: &str| {
            item.get(name)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };
        words.push(ExtractedWord {
            word: word.to_string(),
            frequency: 1,
            part_of_speech: text_field("pos"),
            meaning: text_field("translation"),
        });
    }
    words
}

/// 通过 agent 按意图生成单词（`existing` 为词汇本里已有的词，小写）
#[allow(clippy::too_many_arguments)]
pub async fn generate_words(
    paths: &AgentPaths,
    model: &AIModelConfig,
    profile: &PromptProfile,
    scene: &str,
    intent: &str,
    count: usize,
    existing: &HashSet<String>,
    known_tags: &[String],
    logger: &Logger,
) -> AppResult<WordExtractionResult> {
    let mut list: Vec<&str> = existing.iter().map(String::as_str).collect();
    list.sort_unstable();
    let message = prompts::message(
        MessageTemplate::GenerateWords,
        &[
            ("scene", scene),
            ("intent", intent.trim()),
            ("count", &count.to_string()),
            ("existing", &list.join(", ")),
            ("tags", &known_tags.join("、")),
        ],
    );
    let TaskRun {
        outcome,
        stats,
        elapsed,
    } = run_task(
        paths,
        &generate_words_task(profile),
        model,
        &message,
        logger,
        |_| {},
    )
    .await?;
    let submission = outcome
        .last_successful_call("submit_generated_words")
        .ok_or_else(|| AppError::ExternalServiceError("没有得到单词，请再试一次".to_string()))?;
    let words = generated_from_submission(&submission.details, existing, count);
    let tags = crate::services::tag::tags_from_submission(&submission.details);
    logger.info(
        "AGENT",
        &format!(
            "generate-words 完成：model={} requested={} words={} 用时 {:.1}s tokens={} cost={} retries={}",
            model.model_id,
            count,
            words.len(),
            elapsed.as_secs_f64(),
            stats["tokens"]["total"],
            stats["cost"],
            outcome.retries
        ),
    );
    if words.is_empty() {
        return Err(AppError::ExternalServiceError(
            "没有生成可用的单词，请把描述写得更具体一些再试".to_string(),
        ));
    }
    let count = words.len();
    Ok(WordExtractionResult {
        words,
        total_count: count,
        unique_count: count,
        tags,
    })
}

pub fn phonics_batch_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "phonics-batch",
        system_prompt: prompts::system_prompt(PromptTask::Phonics, profile, &[]),
        tools: &["submit_phonics"],
        default_thinking: "low",
    }
}

/// 一批拼读分析的结果：成功的条目与模型没有返回的单词
#[derive(Debug, Default)]
pub struct PhonicsBatchOutcome {
    pub analyzed: Vec<PhonicsWord>,
    pub missing: Vec<String>,
    /// 不在请求里的提交：模型把请求的词改了（多为纠正拼写，如 some one → someone），word 为模型给的写法
    pub corrected: Vec<PhonicsWord>,
}

/// `submit_phonics` 参数 → 结果：只接受请求中的单词（忽略大小写、去重），返回未覆盖的单词
pub fn phonics_from_submission(details: &Value, requested: &[String]) -> PhonicsBatchOutcome {
    let mut remaining: Vec<&String> = requested.iter().collect();
    let mut analyzed = Vec::new();
    let mut corrected = Vec::new();
    for item in details
        .get("words")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let field = |name: &str| {
            item.get(name)
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or_default()
                .to_string()
        };
        let word = field("word");
        let pos = remaining
            .iter()
            .position(|r| r.trim().eq_ignore_ascii_case(&word));
        // 不是本批请求的词：先记下（可能是纠正了拼写）；重复提交的忽略
        let matched = pos.map(|p| remaining.remove(p).trim().to_string());
        if matched.is_none()
            && (word.is_empty()
                || requested
                    .iter()
                    .any(|r| r.trim().eq_ignore_ascii_case(&word)))
        {
            continue;
        }
        let parsed = PhonicsWord {
            word: matched.clone().unwrap_or_else(|| word.clone()),
            frequency: 1,
            chinese_translation: field("chinese_translation"),
            pos_abbreviation: field("pos_abbreviation"),
            pos_english: field("pos_english"),
            pos_chinese: field("pos_chinese"),
            ipa: field("ipa"),
            syllables: field("syllables"),
            phonics_rule: field("phonics_rule"),
            analysis_explanation: field("analysis_explanation"),
            phrase_type: match field("phrase_type").as_str() {
                t @ ("phrasal_verb" | "collocation" | "idiom" | "fixed") => t.to_string(),
                _ => String::new(),
            },
            separable: item
                .get("separable")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            examples: item
                .get("examples")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|e| {
                    let text = |k: &str| e.get(k).and_then(Value::as_str).map(str::trim);
                    let (sentence, translation) = (text("sentence")?, text("translation")?);
                    (!sentence.is_empty() && !translation.is_empty()).then(|| WordExample {
                        sentence: sentence.to_string(),
                        translation: translation.to_string(),
                    })
                })
                .collect(),
        };
        if matched.is_some() {
            analyzed.push(parsed);
        } else {
            corrected.push(parsed);
        }
    }
    PhonicsBatchOutcome {
        analyzed,
        missing: remaining.into_iter().cloned().collect(),
        corrected,
    }
}

/// 拼读分析的上下文：词汇本场景 + 生成 / 提取时已确定的中文释义（小写单词 → 释义）
#[derive(Debug, Clone, Default)]
pub struct PhonicsContext {
    pub scene: String,
    pub meanings: std::collections::HashMap<String, String>,
}

impl PhonicsContext {
    /// 这一批里有已确定释义的单词，每行 “单词：释义”
    pub fn hint_lines(&self, words: &[String]) -> String {
        words
            .iter()
            .filter_map(|w| {
                let meaning = self.meanings.get(&w.to_lowercase())?.trim();
                (!meaning.is_empty()).then(|| format!("{}：{}", w, meaning))
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// 通过 agent 分析一批单词（submit_phonics 自带校验，模型可修正后重交）
pub async fn analyze_phonics_batch(
    paths: &AgentPaths,
    model: &AIModelConfig,
    profile: &PromptProfile,
    context: &PhonicsContext,
    words: &[String],
    logger: &Logger,
) -> AppResult<PhonicsBatchOutcome> {
    let TaskRun {
        outcome,
        stats,
        elapsed,
    } = run_task(
        paths,
        &phonics_batch_task(profile),
        model,
        &prompts::message(
            MessageTemplate::PhonicsBatch,
            &[
                ("scene", &context.scene),
                ("count", &words.len().to_string()),
                ("words", &words.join(", ")),
                ("hints", &context.hint_lines(words)),
            ],
        ),
        logger,
        |_| {},
    )
    .await?;
    let rejected = outcome
        .tool_calls
        .iter()
        .filter(|c| c.tool_name == "submit_phonics" && c.is_error)
        .count();
    let submission = outcome
        .last_successful_call("submit_phonics")
        .ok_or_else(|| {
            let last_problem = outcome
                .tool_calls
                .iter()
                .rev()
                .find(|c| c.is_error)
                .map(|c| c.content_text.chars().take(300).collect::<String>())
                .unwrap_or_else(|| "没有得到分析结果".to_string());
            AppError::ExternalServiceError(format!("拼读分析未通过校验：{}", last_problem))
        })?;

    let result = phonics_from_submission(&submission.details, words);
    logger.info(
        "AGENT",
        &format!(
            "phonics-batch 完成：model={} 请求 {} 词，成功 {}，缺失 {}，校验退回 {} 次，用时 {:.1}s tokens={} cost={}",
            model.model_id,
            words.len(),
            result.analyzed.len(),
            result.missing.len(),
            rejected,
            elapsed.as_secs_f64(),
            stats["tokens"]["total"],
            stats["cost"],
        ),
    );
    Ok(result)
}

pub fn plan_order_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "plan-word-order",
        system_prompt: prompts::system_prompt(PromptTask::Plan, profile, &[]),
        tools: &["submit_learning_order"],
        default_thinking: "low",
    }
}

/// `submit_learning_order` 参数 → 判断列表（保持模型给出的顺序；字段缺失的条目跳过，交由 normalize_order 补齐）
pub fn assessments_from_submission(details: &Value) -> Vec<WordAssessment> {
    details
        .get("order")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            Some(WordAssessment {
                word_id: item.get("id")?.as_i64()?,
                difficulty: item.get("difficulty").and_then(Value::as_i64).unwrap_or(3) as i32,
                priority: item
                    .get("priority")
                    .and_then(Value::as_str)
                    .unwrap_or("medium")
                    .to_string(),
            })
        })
        .collect()
}

/// 给出全部单词的学习顺序与难度 / 优先级（日程由 services::study_planning 计算）。
/// `on_progress(收到的事件数)` 用于更新规划进度；`cancelled()` 为真时中止。
pub async fn plan_word_order(
    paths: &AgentPaths,
    model: &AIModelConfig,
    profile: &PromptProfile,
    words: &[PlanWord],
    logger: &Logger,
    cancelled: impl Fn() -> bool,
    mut on_progress: impl FnMut(u32),
) -> AppResult<Vec<WordAssessment>> {
    let lines: Vec<String> = words
        .iter()
        .map(|w| {
            format!(
                "{}｜{}｜{}",
                w.word_id,
                w.word,
                w.meaning.as_deref().unwrap_or("").trim()
            )
        })
        .collect();
    let message = prompts::message(
        MessageTemplate::PlanOrder,
        &[
            ("count", &words.len().to_string()),
            ("lines", &lines.join("\n")),
        ],
    );
    let mut events = 0u32;
    let run = run_task_cancellable(
        paths,
        &plan_order_task(profile),
        model,
        &message,
        logger,
        cancelled,
        |_| {
            events += 1;
            on_progress(events);
        },
    )
    .await?;
    let submission = run
        .outcome
        .last_successful_call("submit_learning_order")
        .ok_or_else(|| {
            AppError::ExternalServiceError("没有排出学习顺序，请再试一次".to_string())
        })?;
    let assessed = assessments_from_submission(&submission.details);
    logger.info(
        "AGENT",
        &format!(
            "plan-word-order 完成：model={} 单词 {}，模型给出 {}，用时 {:.1}s tokens={} cost={}",
            model.model_id,
            words.len(),
            assessed.len(),
            run.elapsed.as_secs_f64(),
            run.stats["tokens"]["total"],
            run.stats["cost"],
        ),
    );
    Ok(assessed)
}

// ==================== 例句补充 / 重新生成 ====================

/// 例句生成方式
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExampleMode {
    /// 在已有例句之后补充新的例句
    Append,
    /// 用新的例句替换全部已有例句
    Replace,
}

pub fn word_examples_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "word-examples",
        system_prompt: prompts::system_prompt(PromptTask::Examples, profile, &[]),
        tools: &["submit_examples"],
        default_thinking: "low",
    }
}

pub fn word_examples_message(word: &Word, mode: ExampleMode, scene: &str) -> String {
    let examples = numbered_examples(&word.examples);
    prompts::message(
        MessageTemplate::WordExamples,
        &[
            ("scene", scene),
            ("word", word.word.trim()),
            ("meaning", word.meaning.trim()),
            ("pos", word_pos(word).unwrap_or("")),
            ("examples", &examples),
            ("append", if mode == ExampleMode::Append { "1" } else { "" }),
            (
                "replace",
                if mode == ExampleMode::Replace {
                    "1"
                } else {
                    ""
                },
            ),
        ],
    )
}

fn trimmed(v: &Option<String>) -> Option<&str> {
    v.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

/// 词性：优先中文词性
fn word_pos(word: &Word) -> Option<&str> {
    trimmed(&word.pos_chinese).or(trimmed(&word.part_of_speech))
}

/// 已有例句，按 “1. 英文 —— 中文” 逐行编号
fn numbered_examples(examples: &[WordExample]) -> String {
    examples
        .iter()
        .enumerate()
        .map(|(i, e)| format!("{}. {} —— {}", i + 1, e.sentence, e.translation))
        .collect::<Vec<_>>()
        .join(
            "
",
        )
}

/// 单词资料（讲解、答疑共用）
/// 词组的类型与能否拆开（单词为空）
fn phrase_facts(word: &Word) -> String {
    if !crate::services::passage_rules::is_phrase(&word.word) {
        return String::new();
    }
    let kind = match word.phrase_type.as_deref() {
        Some("phrasal_verb") => "短语动词",
        Some("collocation") => "固定搭配",
        Some("idiom") => "习语",
        Some("fixed") => "固定短语",
        _ => "词组",
    };
    if word.separable {
        format!("{kind}，可以拆开用（宾语放在中间）")
    } else {
        kind.to_string()
    }
}

fn word_facts(word: &Word) -> String {
    prompts::message(
        MessageTemplate::WordFacts,
        &[
            ("word", word.word.trim()),
            ("phrase", &phrase_facts(word)),
            ("meaning", word.meaning.trim()),
            ("pos", word_pos(word).unwrap_or("")),
            ("ipa", trimmed(&word.ipa).unwrap_or("")),
            ("syllables", trimmed(&word.syllables).unwrap_or("")),
            ("phonics_rule", trimmed(&word.phonics_rule).unwrap_or("")),
            (
                "phonics_explanation",
                trimmed(&word.analysis_explanation).unwrap_or(""),
            ),
            ("examples", &numbered_examples(&word.examples)),
        ],
    )
}

/// 例句的词集合（小写、只取字母词、忽略冠词），用于判断“只改了一两个词”的近似重复
fn sentence_words(sentence: &str) -> HashSet<String> {
    sentence
        .split(|c: char| !c.is_ascii_alphabetic() && c != '\'')
        .map(|w| w.trim_matches('\'').to_ascii_lowercase())
        .filter(|w| !w.is_empty() && !matches!(w.as_str(), "a" | "an" | "the"))
        .collect()
}

/// 近似重复：两句的词集合重合度（Jaccard）≥ 0.8，如
/// "All the students are in class." 与 "All students are in the class!"
pub fn is_near_duplicate(a: &str, b: &str) -> bool {
    let (x, y) = (sentence_words(a), sentence_words(b));
    if x.is_empty() || y.is_empty() {
        return a.trim().eq_ignore_ascii_case(b.trim());
    }
    let shared = x.intersection(&y).count() as f64;
    let union = x.union(&y).count() as f64;
    shared / union >= 0.8
}

/// `submit_examples` 参数 → 例句：去空白，丢弃不完整的条目，以及与已有例句或本次前面的例句
/// 相同 / 近似重复（只改了一两个词）的句子
pub fn examples_from_submission(details: &Value, existing: &[WordExample]) -> Vec<WordExample> {
    let mut kept: Vec<String> = existing.iter().map(|e| e.sentence.clone()).collect();
    let mut result = Vec::new();
    for e in details
        .get("examples")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let text = |k: &str| e.get(k).and_then(Value::as_str).map(str::trim);
        let (Some(sentence), Some(translation)) = (text("sentence"), text("translation")) else {
            continue;
        };
        if sentence.is_empty()
            || translation.is_empty()
            || kept.iter().any(|k| is_near_duplicate(k, sentence))
        {
            continue;
        }
        kept.push(sentence.to_string());
        result.push(WordExample {
            sentence: sentence.to_string(),
            translation: translation.to_string(),
        });
    }
    result
}

/// 生成新例句（只返回本次新写的；补充时已排除与已有例句重复的句子）
pub async fn generate_examples(
    paths: &AgentPaths,
    model: &AIModelConfig,
    profile: &PromptProfile,
    scene: &str,
    word: &Word,
    mode: ExampleMode,
    logger: &Logger,
) -> AppResult<Vec<WordExample>> {
    let run = run_task(
        paths,
        &word_examples_task(profile),
        model,
        &word_examples_message(word, mode, scene),
        logger,
        |_| {},
    )
    .await?;
    let details = run
        .outcome
        .last_successful_call("submit_examples")
        .ok_or_else(|| AppError::ExternalServiceError("没有写出例句，请再试一次".to_string()))?;
    let existing: &[WordExample] = match mode {
        ExampleMode::Append => &word.examples,
        ExampleMode::Replace => &[],
    };
    let examples = examples_from_submission(&details.details, existing);
    if examples.is_empty() {
        return Err(AppError::ExternalServiceError(
            "没有写出新的例句，请再试一次".to_string(),
        ));
    }
    logger.info(
        "WORD_EXAMPLES",
        &format!(
            "「{}」{}例句 {} 条，用时 {:.1}s",
            word.word,
            if mode == ExampleMode::Append {
                "补充"
            } else {
                "重新生成"
            },
            examples.len(),
            run.elapsed.as_secs_f64()
        ),
    );
    Ok(examples)
}

// ==================== AI 老师答疑 ====================

/// 带入上下文的最近对话轮数（学生 + 老师各算一条）
pub const TUTOR_HISTORY_LIMIT: usize = 12;

/// AI 老师答疑：无工具，直接输出简短回答（流式）
pub fn word_tutor_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "word-tutor",
        system_prompt: prompts::system_prompt(PromptTask::Tutor, profile, &[]),
        tools: &[],
        default_thinking: "low",
    }
}

/// AI 老师独立对话可用的工具：问学习者（pi 扩展 UI）、推荐下一步与给对话起标题（界面元信息，结构化交付）、读对话资料夹里的文件（只读，与素材阅读同一套）+ 拼读的 MCP 服务
pub const TUTOR_CHAT_TOOLS: [&str; 10] = [
    "ask_user",
    // 拼读 MCP 的少用工具按需加载（deferred），由 pi 的 tool_search 找到再声明
    "tool_search",
    "suggest_replies",
    "name_conversation",
    "list_material",
    "read_pdf_text",
    "view_pdf_page",
    "view_image",
    "read_text",
    "mcp__pindu__*",
];

/// 关掉「推荐下一步」时的工具（不含 suggest_replies）
pub const TUTOR_CHAT_TOOLS_NO_SUGGESTIONS: [&str; 9] = [
    "ask_user",
    "tool_search",
    "name_conversation",
    "list_material",
    "read_pdf_text",
    "view_pdf_page",
    "view_image",
    "read_text",
    "mcp__pindu__*",
];

/// AI 老师独立对话（常驻会话，pi 保存对话）。`permission` 是「设置 → AI 老师」的改动权限，
/// 由 sidecar 的确认门执行，这里只把规则写进提示词；`suggestions` 关掉时不给推荐下一步的工具
pub fn tutor_chat_task(profile: &PromptProfile, permission: &str, suggestions: bool) -> AgentTask {
    let mut extra = vec![(
        "permission_rule",
        prompts::tutor_permission_rule(permission),
    )];
    if suggestions {
        extra.push(("suggestions", "1"));
    }
    AgentTask {
        name: "tutor-chat",
        system_prompt: prompts::system_prompt(PromptTask::Chat, profile, &extra),
        tools: if suggestions {
            &TUTOR_CHAT_TOOLS
        } else {
            &TUTOR_CHAT_TOOLS_NO_SUGGESTIONS
        },
        default_thinking: "low",
    }
}

/// 对话练习可用的工具（D92 / D95）：给回答开头，以及练习工具服务（`mcp::dialogue_tools`：练习进度、用词评价、
/// 纠正卡片、值得记下的词、收尾总结、读 / 查素材资料）；不连 AI 老师的拼读工具。练习是语音通话，不用 ask_user 出选择题（口头问就好），
/// 也不插跟读之类的练习环节。对话练习的工具：回答开头 + 练习工具（sidecar 里的同名本地工具转调练习服务 `mcp__dialogue__*`，
/// 记录成功、老师这一轮已经说过话时结束这一轮——通话里一轮只说一段话，D95）。
/// `mcp__dialogue__*` 让 pi 开 MCP 并保留练习服务的工具；它们是 codemode（`agent/src/tools/dialogue.ts`），不声明给模型
pub const DIALOGUE_TOOLS: [&str; 9] = [
    "suggest_answers",
    "review_word_use",
    "give_feedback",
    "note_new_word",
    "finish_practice",
    "practice_status",
    "read_material",
    "search_material",
    "mcp__dialogue__*",
];

/// 对话练习：AI 老师主导的英语对话，工作心智放进系统提示词（`prompts::dialogue_mindset`）
pub fn dialogue_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "dialogue",
        system_prompt: prompts::system_prompt(
            PromptTask::Dialogue,
            profile,
            &[("mindset", prompts::dialogue_mindset())],
        ),
        tools: &DIALOGUE_TOOLS,
        default_thinking: "low",
    }
}

/// 答疑请求：单词资料 + 已有讲解 + 最近对话 + 本次问题
/// 最近的对话（学生 / 老师）按行排列
pub(crate) fn tutor_history(history: &[ChatTurn]) -> String {
    let recent = &history[history.len().saturating_sub(TUTOR_HISTORY_LIMIT)..];
    recent
        .iter()
        .map(|t| {
            let who = if t.role == "teacher" {
                "老师"
            } else {
                "学生"
            };
            format!("{}：{}", who, t.content.trim())
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// 围绕短文里一句话的答疑消息：原句、译文、上下文、看过的句子分析、最近对话
pub struct SentenceTutorFacts<'a> {
    pub sentence: &'a str,
    pub zh: &'a str,
    pub title: &'a str,
    pub context: &'a str,
    pub analysis: &'a str,
}

pub fn sentence_tutor_message(
    facts: &SentenceTutorFacts<'_>,
    history: &[ChatTurn],
    question: &str,
) -> String {
    prompts::message(
        MessageTemplate::SentenceTutor,
        &[
            ("sentence", facts.sentence.trim()),
            ("zh", facts.zh.trim()),
            ("title", facts.title.trim()),
            ("context", facts.context.trim()),
            ("analysis", facts.analysis.trim()),
            ("history", &tutor_history(history)),
            ("question", question.trim()),
        ],
    )
}

/// 围绕整篇短文 / 场景片段的答疑消息：标题、逐句台词（英文 + 中文，太长时截断）、词汇、片段的内容讲解、最近对话
pub fn passage_tutor_message(
    title: &str,
    lines: &[(String, String)],
    targets: &[String],
    guide: &str,
    history: &[ChatTurn],
    question: &str,
) -> String {
    let mut text = String::new();
    for (i, (en, zh)) in lines.iter().enumerate() {
        let line = if zh.trim().is_empty() {
            format!("{}. {}\n", i + 1, en.trim())
        } else {
            format!("{}. {}（{}）\n", i + 1, en.trim(), zh.trim())
        };
        if text.chars().count() + line.chars().count() > MAX_PASSAGE_TUTOR_CHARS {
            text.push_str("……（后面还有，略）\n");
            break;
        }
        text.push_str(&line);
    }
    prompts::message(
        MessageTemplate::PassageTutor,
        &[
            ("title", title.trim()),
            ("lines", text.trim_end()),
            ("targets", &targets.join(", ")),
            ("guide", guide.trim()),
            ("history", &tutor_history(history)),
            ("question", question.trim()),
        ],
    )
}

/// 整篇答疑时台词最多带这么多字（太长的视频片段截断，免得上下文过长）
const MAX_PASSAGE_TUTOR_CHARS: usize = 12_000;

/// 题型的中文名（点评消息里用）
fn question_kind_label(kind: &str) -> &'static str {
    match kind {
        "cloze" => "选词填空",
        "choice" => "选择",
        "true_false" => "判断",
        "open" => "开放题",
        "word_meaning" => "看词选释义",
        "word_context" => "语境义",
        "word_synonym" => "近义替换",
        "word_fill" => "选词完成句子",
        "word_match" => "词义配对",
        _ => "题目",
    }
}

/// 选项下标（"0"、"1"…）写成「B. 选项内容」；不是下标时原样返回
fn option_text(options: &[String], value: &str) -> String {
    match value
        .trim()
        .parse::<usize>()
        .ok()
        .and_then(|i| options.get(i).map(|o| (i, o)))
    {
        Some((i, o)) => format!("{}. {}", (b'A' + i as u8) as char, o.trim()),
        None => value.trim().to_string(),
    }
}

/// 一次作答的逐题记录：题目、正确答案、学生的答案、对错、讲解（开放题是得分与评语）
pub fn attempt_review_text(
    passage: &crate::types::passage::Passage,
    set: &crate::types::passage::QuestionSet,
    attempt: &crate::types::passage::PassageAttempt,
) -> String {
    let mut blocks = Vec::new();
    let blank = |v: &str| {
        if v.trim().is_empty() {
            "（没答）".to_string()
        } else {
            v.trim().to_string()
        }
    };
    for (n, q) in set.questions.iter().enumerate() {
        let mut lines = Vec::new();
        let label = question_kind_label(&q.kind);
        match q.kind.as_str() {
            "cloze" => {
                let r = attempt.cloze_results.iter().find(|r| r.question_id == q.id);
                let (given, correct) = r
                    .map(|r| (r.given.as_str(), r.correct))
                    .unwrap_or(("", false));
                lines.push(format!(
                    "第 {} 题（{}）{}",
                    n + 1,
                    label,
                    if correct { "✓" } else { "✗" }
                ));
                if let Some(sentence) = q
                    .sentence_index
                    .and_then(|i| passage.sentences.get(i as usize))
                {
                    lines.push(format!("所在句子：{}", sentence.en.trim()));
                }
                lines.push(format!(
                    "正确答案：{}",
                    q.answer.as_deref().unwrap_or("").trim()
                ));
                lines.push(format!("学生填的：{}", blank(given)));
            }
            _ => {
                let r = attempt
                    .question_results
                    .iter()
                    .find(|r| r.question_id == q.id);
                let given = r.map(|r| r.given.as_str()).unwrap_or("");
                let mark = match r.and_then(|r| r.correct) {
                    Some(true) => " ✓",
                    Some(false) => " ✗",
                    None => "",
                };
                lines.push(format!("第 {} 题（{}）{}", n + 1, label, mark));
                if q.kind == "open" {
                    lines.push(format!("题目：{}", q.stem.trim()));
                    lines.push(format!("学生的回答：{}", blank(given)));
                    if let Some(r) = r {
                        if let Some(score) = r.score {
                            lines.push(format!(
                                "得分：{}/{}",
                                score,
                                passage_rules::OPEN_MAX_SCORE
                            ));
                        }
                        if let Some(feedback) =
                            r.feedback.as_deref().filter(|f| !f.trim().is_empty())
                        {
                            lines.push(format!("评语：{}", feedback.trim()));
                        }
                    }
                    if let Some(reference) = q
                        .reference_answer
                        .as_deref()
                        .filter(|f| !f.trim().is_empty())
                    {
                        lines.push(format!("参考答案：{}", reference.trim()));
                    }
                } else if q.kind == "true_false" {
                    let tf = |v: &str| match v.trim() {
                        "true" => "对".to_string(),
                        "false" => "错".to_string(),
                        other => blank(other),
                    };
                    lines.push(format!("题目：{}", q.stem.trim()));
                    lines.push(format!(
                        "正确答案：{}",
                        tf(q.answer.as_deref().unwrap_or(""))
                    ));
                    lines.push(format!("学生答：{}", tf(given)));
                } else if q.kind == "word_match" {
                    // 配对：每个词一道，定义列表同组共用，只写这个词的正确定义与学生配的
                    lines.push(format!(
                        "词：{}",
                        q.word.as_deref().unwrap_or(&q.stem).trim()
                    ));
                    lines.push(format!(
                        "正确定义：{}",
                        option_text(&q.options, q.answer.as_deref().unwrap_or(""))
                    ));
                    lines.push(format!(
                        "学生配的：{}",
                        if given.trim().is_empty() {
                            "（没答）".to_string()
                        } else {
                            option_text(&q.options, given)
                        }
                    ));
                } else {
                    if let Some(word) = q.word.as_deref().filter(|w| !w.trim().is_empty()) {
                        lines.push(format!("练的词：{}", word.trim()));
                    }
                    lines.push(format!("题目：{}", q.stem.trim()));
                    let options: Vec<String> = (0..q.options.len())
                        .map(|i| option_text(&q.options, &i.to_string()))
                        .collect();
                    if !options.is_empty() {
                        lines.push(format!("选项：{}", options.join(" / ")));
                    }
                    lines.push(format!(
                        "正确答案：{}",
                        option_text(&q.options, q.answer.as_deref().unwrap_or(""))
                    ));
                    lines.push(format!(
                        "学生选的：{}",
                        if given.trim().is_empty() {
                            "（没答）".to_string()
                        } else {
                            option_text(&q.options, given)
                        }
                    ));
                }
            }
        }
        if let Some(explanation) = q.explanation.as_deref().filter(|e| !e.trim().is_empty()) {
            lines.push(format!("题目讲解：{}", explanation.trim()));
        }
        blocks.push(lines.join("\n"));
    }
    blocks.join("\n\n")
}

/// 点评一次练习的消息：短文原文（截断）、练习方式与成绩、逐题作答、最近对话、这次的问题
pub fn attempt_tutor_message(
    passage: &crate::types::passage::Passage,
    set: &crate::types::passage::QuestionSet,
    attempt: &crate::types::passage::PassageAttempt,
    history: &[ChatTurn],
    question: &str,
) -> String {
    let mut text = String::new();
    for (i, s) in passage.sentences.iter().enumerate() {
        let line = if s.zh.trim().is_empty() {
            format!("{}. {}\n", i + 1, s.en.trim())
        } else {
            format!("{}. {}（{}）\n", i + 1, s.en.trim(), s.zh.trim())
        };
        if text.chars().count() + line.chars().count() > MAX_ATTEMPT_PASSAGE_CHARS {
            text.push_str("……（后面还有，略）\n");
            break;
        }
        text.push_str(&line);
    }
    let mode = match attempt.mode.as_str() {
        "listening" => "听力（先听后答，答题时看不到原文）",
        "vocab" => "词汇理解（全英文的词义理解题）",
        _ => "阅读理解",
    };
    let mut score = Vec::new();
    if attempt.objective_total > 0 {
        score.push(format!(
            "客观题答对 {}/{}",
            attempt.objective_correct, attempt.objective_total
        ));
    }
    if let (Some(got), Some(total)) = (attempt.open_score, attempt.open_total) {
        score.push(format!("开放题 {}/{}", got, total));
    }
    prompts::message(
        MessageTemplate::AttemptTutor,
        &[
            ("title", passage.title.trim()),
            ("mode", mode),
            ("score", &score.join("，")),
            ("lines", text.trim_end()),
            ("questions", &attempt_review_text(passage, set, attempt)),
            ("history", &tutor_history(history)),
            ("question", question.trim()),
        ],
    )
}

/// 计划某一天的全部练习（今天的学习总结点评，D80）：单词逐个的检查点、每套题的逐题作答、朗读
#[allow(clippy::too_many_arguments)]
pub fn day_tutor_message(
    plan: &str,
    method: &str,
    summary: &str,
    words: &[crate::types::study::WordPracticeState],
    sets: &[(String, String)],
    reads: &[String],
    history: &[ChatTurn],
    question: &str,
) -> String {
    let word_lines = practice_word_lines(words);
    let mut set_text = String::new();
    for (title, questions) in sets {
        let block = format!("■ {title}\n{questions}");
        if !set_text.is_empty()
            && set_text.chars().count() + block.chars().count() > MAX_DAY_SETS_CHARS
        {
            set_text.push_str(&format!("\n\n■ {title}（题目太多，这一套不逐题列出）"));
            continue;
        }
        if !set_text.is_empty() {
            set_text.push_str("\n\n");
        }
        set_text.push_str(&block);
    }
    prompts::message(
        MessageTemplate::DayTutor,
        &[
            ("plan", plan),
            ("method", method),
            ("summary", summary),
            ("words", &word_lines),
            ("sets", &set_text),
            ("reads", &reads.join("\n")),
            ("history", &tutor_history(history)),
            ("question", question.trim()),
        ],
    )
}

/// 单词拼读每个词的情况（今天的点评与一次练习的点评共用）：刚学写 / 隔词写 / 听写 / 小测的 ✓ ✗ —；
/// 词多时（突击一天几百个）只逐个列没通过的、跳过的，通过的只给个数
pub fn practice_word_lines(words: &[crate::types::study::WordPracticeState]) -> String {
    let mark = |r: Option<bool>| match r {
        Some(true) => "✓",
        Some(false) => "✗",
        None => "—",
    };
    let word_lines: Vec<String> = words
        .iter()
        .map(|w| {
            let head = format!("{}（{}）", w.word_info.word, w.word_info.meaning);
            if w.known && w.step_attempts.iter().all(|a| *a == 0) {
                return format!("{head}：点了「我已掌握」跳过");
            }
            let step = |i: usize| {
                (w.step_attempts.get(i).copied().unwrap_or(0) > 0)
                    .then(|| w.step_results.get(i).copied().unwrap_or(false))
            };
            if w.is_review {
                let how = if w.review_mode == "recognize" {
                    "认读（看英文选意思）"
                } else {
                    "听写"
                };
                format!("{head}：复习，{how} {}", mark(step(2)))
            } else {
                format!(
                    "{head}：刚学写 {} 隔词写 {} 听写 {} 小测 {}{}",
                    mark(step(0)),
                    mark(step(1)),
                    mark(step(2)),
                    mark(w.review_correct),
                    if w.known {
                        "（点了「我已掌握」）"
                    } else {
                        ""
                    }
                )
            }
        })
        .collect();
    // 词多时（突击一天几百个）只逐个列没通过的、跳过的，通过的只给个数；题组总长封顶（每次追问都整段重发）
    let word_lines = if word_lines.len() > MAX_DAY_WORD_LINES {
        let notable: Vec<String> = words
            .iter()
            .zip(word_lines)
            .filter(|(w, _)| !(w.passed && w.review_correct != Some(false)) || w.known)
            .map(|(_, line)| line)
            .collect();
        let passed = words.len() - notable.len();
        let more = notable.len().saturating_sub(MAX_DAY_WORD_LINES);
        let mut kept: Vec<String> = notable.into_iter().take(MAX_DAY_WORD_LINES).collect();
        kept.push(if more > 0 {
            format!("（另有 {more} 个没通过或跳过的词、{passed} 个通过的词，不逐个列出）")
        } else {
            format!("（其余 {passed} 个词都通过了，不逐个列出）")
        });
        kept
    } else {
        word_lines
    };
    word_lines.join("\n")
}

/// 点评一次单词拼读练习的消息（练习结果页）
pub fn session_tutor_message(
    plan: &str,
    method: &str,
    summary: &str,
    words: &[crate::types::study::WordPracticeState],
    history: &[ChatTurn],
    question: &str,
) -> String {
    prompts::message(
        MessageTemplate::SessionTutor,
        &[
            ("plan", plan),
            ("method", method),
            ("summary", summary),
            ("words", &practice_word_lines(words)),
            ("history", &tutor_history(history)),
            ("question", question.trim()),
        ],
    )
}

/// 一天的点评最多逐个列这么多个词
const MAX_DAY_WORD_LINES: usize = 80;
/// 一天的点评里各套题的逐题作答最多这么多字
const MAX_DAY_SETS_CHARS: usize = 24_000;

/// 点评练习时原文最多带这么多字（题目本身更重要）
const MAX_ATTEMPT_PASSAGE_CHARS: usize = 8_000;

pub fn word_tutor_message(
    word: &Word,
    scene: &str,
    explanation: Option<&str>,
    history: &[ChatTurn],
    question: &str,
) -> String {
    prompts::message(
        MessageTemplate::WordTutor,
        &[
            ("scene", scene),
            ("facts", &word_facts(word)),
            ("explanation", explanation.map(str::trim).unwrap_or("")),
            ("history", &tutor_history(history)),
            ("question", question.trim()),
        ],
    )
}

/// 讲解 / 答疑的结果：正文 + 推荐追问（模型没给时为空，界面用固定建议）
#[derive(Debug, Clone, PartialEq)]
pub struct AiReply {
    pub content: String,
    pub follow_ups: Vec<String>,
}

impl AiReply {
    fn from_output(text: &str, asked: &[&str]) -> Self {
        let (content, follow_ups) = follow_up::split(&clean_markdown(text), asked);
        Self {
            content: clean_markdown(&content),
            follow_ups,
        }
    }
}

/// 回答学生的问题；`on_delta` 收到流式文本增量（追问部分不推送）；`asked` 为已问过的问题，不再推荐
pub async fn ask_tutor(
    paths: &AgentPaths,
    model: &AIModelConfig,
    profile: &PromptProfile,
    message: &str,
    logger: &Logger,
    asked: &[&str],
    mut on_delta: impl FnMut(&str),
) -> AppResult<AiReply> {
    let mut gate = follow_up::StreamGate::default();
    let run = run_task(
        paths,
        &word_tutor_task(profile),
        model,
        message,
        logger,
        |event| {
            if let AgentEvent::TextDelta(delta) = event {
                let visible = gate.push(delta);
                if !visible.is_empty() {
                    on_delta(&visible);
                }
            }
        },
    )
    .await?;
    let reply = AiReply::from_output(&run.outcome.text, asked);
    if reply.content.is_empty() {
        return Err(AppError::ExternalServiceError(
            "老师没有答上来，请再问一次".to_string(),
        ));
    }
    Ok(reply)
}

// ==================== 单词讲解 ====================

/// 单词深度讲解任务：无工具，直接输出 Markdown（展示用的长文本，不是结构化数据）
pub fn explain_word_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "word-explain",
        system_prompt: prompts::system_prompt(PromptTask::Explain, profile, &[]),
        tools: &[],
        // 正确性优先于速度（low 档在易混词、读音断言上出错较多，见 D17）
        default_thinking: "medium",
    }
}

/// 讲解请求：把已有的单词资料（释义、拼读、例句）交给模型，讲解与练习页保持一致
pub fn explain_word_message(word: &Word, scene: &str) -> String {
    prompts::message(
        MessageTemplate::ExplainWord,
        &[("scene", scene), ("facts", &word_facts(word))],
    )
}

/// 去掉模型偶尔包在整段外面的 ```markdown 代码块
pub fn clean_markdown(text: &str) -> String {
    let trimmed = text.trim();
    let inner = trimmed
        .strip_prefix("```markdown")
        .or_else(|| trimmed.strip_prefix("```md"))
        .or_else(|| trimmed.strip_prefix("```"))
        .and_then(|rest| rest.trim_end().strip_suffix("```"));
    inner.unwrap_or(trimmed).trim().to_string()
}

/// 生成单词讲解；`on_delta` 收到流式文本增量（用于前端实时显示，追问部分不推送）
pub async fn explain_word(
    paths: &AgentPaths,
    model: &AIModelConfig,
    profile: &PromptProfile,
    scene: &str,
    word: &Word,
    logger: &Logger,
    mut on_delta: impl FnMut(&str),
) -> AppResult<AiReply> {
    let mut gate = follow_up::StreamGate::default();
    let run = run_task(
        paths,
        &explain_word_task(profile),
        model,
        &explain_word_message(word, scene),
        logger,
        |event| {
            if let AgentEvent::TextDelta(delta) = event {
                let visible = gate.push(delta);
                if !visible.is_empty() {
                    on_delta(&visible);
                }
            }
        },
    )
    .await?;
    let reply = AiReply::from_output(&run.outcome.text, &[]);
    let content = &reply.content;
    if content.chars().count() < 50 {
        // 模型偶尔把讲解都写在思考里、正文几乎为空：记下长度与开头，便于排查
        logger.warn(
            "WORD_EXPLAIN",
            &format!("「{}」讲解太短，没有采用", word.word),
            Some(&format!(
                "正文 {} 字（去掉追问后 {} 字）：{}",
                run.outcome.text.chars().count(),
                content.chars().count(),
                run.outcome.text.chars().take(80).collect::<String>()
            )),
        );
        return Err(AppError::ExternalServiceError(
            "老师没有讲出来，请再试一次".to_string(),
        ));
    }
    logger.info(
        "WORD_EXPLAIN",
        &format!(
            "「{}」讲解已生成：{} 字，{} 个追问，用时 {:.1}s",
            word.word,
            content.chars().count(),
            reply.follow_ups.len(),
            run.elapsed.as_secs_f64()
        ),
    );
    Ok(reply)
}

// ==================== 短文库 ====================

/// 写短文：结构化结果经 submit_passage 交付
pub fn passage_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "passage-generate",
        system_prompt: prompts::system_prompt(PromptTask::Passage, profile, &[]),
        tools: &["submit_passage"],
        // 创作类任务：先构思再写，内容质量优先（D26）
        default_thinking: "medium",
    }
}

/// 出一套阅读理解题：结构化结果经 submit_questions 交付
pub fn passage_questions_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "passage-questions",
        system_prompt: prompts::system_prompt(PromptTask::PassageQuestions, profile, &[]),
        tools: &["submit_questions"],
        default_thinking: "low",
    }
}

/// 词汇理解出题（D66）：结构化结果经 submit_vocab_questions 交付
pub fn vocab_questions_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "vocab-questions",
        system_prompt: prompts::system_prompt(PromptTask::VocabQuestions, profile, &[]),
        tools: &["submit_vocab_questions"],
        // 释义难度、干扰项只有一个正确都要想清楚
        default_thinking: "medium",
    }
}

/// 开放题评分：结构化结果经 submit_grade 交付
pub fn passage_grade_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "passage-grade",
        system_prompt: prompts::system_prompt(PromptTask::PassageGrade, profile, &[]),
        tools: &["submit_grade"],
        default_thinking: "low",
    }
}

/// 一篇短文的要求：场景、必用词、候选词（AI 从中挑 `ai_pick` 个）、篇幅；按内容规划写时带标题与构思
pub struct PassageSpec<'a> {
    pub scene: &'a str,
    /// 已确认的构思（空 = 自由构思）
    pub outline: &'a str,
    pub title: &'a str,
    pub required: &'a [PassageTargetWord],
    pub pool: &'a [PassageTargetWord],
    pub ai_pick: usize,
    /// 挑词偏好（难度、常用程度；空 = 不限）
    pub pick_prefs: &'a str,
    pub min_words: usize,
    pub max_words: usize,
    /// 已有的标签名（让 AI 优先复用）
    pub tags: &'a [String],
}

pub fn passage_message(spec: &PassageSpec) -> String {
    let join = |words: &[PassageTargetWord]| {
        words
            .iter()
            .map(|w| w.word.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let pool = if spec.ai_pick > 0 {
        join(spec.pool)
    } else {
        String::new()
    };
    prompts::message(
        MessageTemplate::PassageGenerate,
        &[
            ("scene", spec.scene),
            ("outline", spec.outline),
            ("title", spec.title),
            ("required_count", &spec.required.len().to_string()),
            ("required", &join(spec.required)),
            ("pool", &pool),
            ("ai_pick", &spec.ai_pick.to_string()),
            ("pick_prefs", spec.pick_prefs),
            ("min_words", &spec.min_words.to_string()),
            ("max_words", &spec.max_words.to_string()),
            ("tags", &spec.tags.join("、")),
        ],
    )
}

/// 内容规划：先决定写几篇、每篇的构思和用词，交给用户确认
pub fn passage_plan_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "passage-plan",
        system_prompt: prompts::system_prompt(PromptTask::PassagePlan, profile, &[]),
        tools: &["submit_passage_plan"],
        default_thinking: "medium",
    }
}

/// 内容规划的输入
pub struct PlanSpec<'a> {
    pub scene: &'a str,
    pub required: &'a [PassageTargetWord],
    pub pool: &'a [PassageTargetWord],
    pub ai_pick: usize,
    /// 挑词偏好（难度、常用程度；空 = 不限）
    pub pick_prefs: &'a str,
    /// 用户偏好的篇幅：short / standard / long
    pub length: &'a str,
    /// 各篇幅的英文词数参考（short / standard / long）
    pub ranges: [(usize, usize); 3],
    /// 对上一版规划的调整意见
    pub feedback: &'a str,
    /// 按描述生成：没有给定单词，AI 自己为各篇选目标词，最多这么多个（0 = 不是这种模式）
    pub free_words: usize,
}

pub fn passage_plan_message(spec: &PlanSpec) -> String {
    let join = |words: &[PassageTargetWord]| {
        words
            .iter()
            .map(|w| w.word.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let range = |(min, max): (usize, usize)| format!("{}–{}", min, max);
    let pool = if spec.ai_pick > 0 {
        join(spec.pool)
    } else {
        String::new()
    };
    prompts::message(
        MessageTemplate::PassagePlan,
        &[
            ("scene", spec.scene),
            ("required_count", &spec.required.len().to_string()),
            ("required", &join(spec.required)),
            ("pool", &pool),
            ("ai_pick", &spec.ai_pick.to_string()),
            ("pick_prefs", spec.pick_prefs),
            ("length", spec.length),
            ("short", &range(spec.ranges[0])),
            ("standard", &range(spec.ranges[1])),
            ("long", &range(spec.ranges[2])),
            ("feedback", spec.feedback),
            (
                "free_words",
                &if spec.free_words > 0 {
                    spec.free_words.to_string()
                } else {
                    String::new()
                },
            ),
        ],
    )
}

/// 规划写几篇短文（Rust 再校验：词只来自必用词与候选池、每词只归一篇、漏掉的必用词补齐）
pub async fn plan_passages(
    paths: &AgentPaths,
    model: &AIModelConfig,
    profile: &PromptProfile,
    spec: &PlanSpec<'_>,
    logger: &Logger,
    cancelled: impl Fn() -> bool,
) -> AppResult<PassagePlan> {
    let run = run_task_cancellable(
        paths,
        &passage_plan_task(profile),
        model,
        &passage_plan_message(spec),
        logger,
        cancelled,
        |_| {},
    )
    .await?;
    let submission = run
        .outcome
        .last_successful_call("submit_passage_plan")
        .ok_or_else(|| AppError::ExternalServiceError("没有规划出内容，请再试一次".to_string()))?;
    let plan = passage_rules::plan_from_submission(
        &submission.details,
        spec.required,
        spec.pool,
        if spec.free_words > 0 {
            spec.free_words
        } else {
            spec.ai_pick
        },
        spec.free_words > 0,
    )
    .map_err(|e| AppError::ExternalServiceError(format!("内容规划不合格：{}，请再试一次", e)))?;
    logger.info(
        "PASSAGE",
        &format!(
            "passage-plan 完成：model={} 必用 {} 篇数 {} 用时 {:.1}s",
            model.model_id,
            spec.required.len(),
            plan.items.len(),
            run.elapsed.as_secs_f64()
        ),
    );
    Ok(plan)
}

/// 写一篇短文（Rust 按请求再校验：必用词都在、AI 挑的词来自候选池且用在正文里）
pub async fn generate_passage(
    paths: &AgentPaths,
    model: &AIModelConfig,
    profile: &PromptProfile,
    spec: &PassageSpec<'_>,
    logger: &Logger,
    cancelled: impl Fn() -> bool,
) -> AppResult<GeneratedPassage> {
    let run = run_task_cancellable(
        paths,
        &passage_task(profile),
        model,
        &passage_message(spec),
        logger,
        cancelled,
        |_| {},
    )
    .await?;
    let submission = run
        .outcome
        .last_successful_call("submit_passage")
        .ok_or_else(|| AppError::ExternalServiceError("短文没有写出来，请再试一次".to_string()))?;
    let passage = passage_rules::passage_from_submission(
        &submission.details,
        spec.required,
        spec.pool,
        spec.ai_pick,
    )
    .map_err(|e| AppError::ExternalServiceError(format!("生成的短文不合格：{}，请再试一次", e)))?;
    logger.info(
        "PASSAGE",
        &format!(
            "passage-generate 完成：model={} 必用 {} 挑选 {}/{} 词数 {} 用时 {:.1}s tokens={} retries={}",
            model.model_id,
            spec.required.len(),
            passage.target_words.len() - spec.required.len(),
            spec.ai_pick,
            passage.word_count,
            run.elapsed.as_secs_f64(),
            run.stats["tokens"]["total"],
            run.outcome.retries
        ),
    );
    Ok(passage)
}

/// 一套题的要求（阅读理解、听力、词汇理解共用）
pub struct QuestionsSpec<'a> {
    pub title: &'a str,
    /// reading / listening / vocab
    pub mode: &'a str,
    pub sentences: &'a [PassageSentence],
    pub targets: &'a [PassageTargetWord],
    pub spec: &'a QuestionSetSpec,
}

pub fn passage_questions_message(q: &QuestionsSpec) -> String {
    let sentences: Vec<String> = q
        .sentences
        .iter()
        .enumerate()
        .map(|(i, s)| format!("{}. {}", i + 1, s.en))
        .collect();
    let targets: Vec<&str> = q.targets.iter().map(|t| t.word.as_str()).collect();
    let difficulty = match q.spec.difficulty.as_str() {
        "basic" => "basic（基础）",
        "advanced" => "advanced（提高）",
        _ => "standard（标准）",
    };
    prompts::message(
        MessageTemplate::PassageQuestions,
        &[
            ("title", q.title),
            ("sentences", &sentences.join("\n")),
            ("targets", &targets.join(", ")),
            (
                "mode",
                if q.mode == "listening" {
                    "听力（只听不看原文）"
                } else {
                    "阅读（看着原文答题）"
                },
            ),
            ("cloze", &q.spec.cloze.to_string()),
            ("choice", &q.spec.choice.to_string()),
            ("true_false", &q.spec.true_false.to_string()),
            ("open", &q.spec.open.to_string()),
            ("difficulty", difficulty),
        ],
    )
}

/// 出一套阅读理解题（Rust 再校验：空位必须是原文里的词，各题型不超过请求数量）
pub async fn generate_questions(
    paths: &AgentPaths,
    model: &AIModelConfig,
    profile: &PromptProfile,
    q: &QuestionsSpec<'_>,
    logger: &Logger,
    cancelled: impl Fn() -> bool,
) -> AppResult<GeneratedQuestionSet> {
    let run = run_task_cancellable(
        paths,
        &passage_questions_task(profile),
        model,
        &passage_questions_message(q),
        logger,
        cancelled,
        |_| {},
    )
    .await?;
    let submission = run
        .outcome
        .last_successful_call("submit_questions")
        .ok_or_else(|| AppError::ExternalServiceError("题目没有出好，请再试一次".to_string()))?;
    let set = passage_rules::questions_from_submission(&submission.details, q.sentences, q.spec)
        .map_err(|e| {
            AppError::ExternalServiceError(format!("生成的题目不合格：{}，请再试一次", e))
        })?;
    logger.info(
        "PASSAGE",
        &format!(
            "passage-questions 完成：model={} 题目 {} 用时 {:.1}s tokens={} retries={}",
            model.model_id,
            set.questions.len(),
            run.elapsed.as_secs_f64(),
            run.stats["tokens"]["total"],
            run.outcome.retries
        ),
    );
    Ok(set)
}

/// 词汇理解的出题消息：要练的词（带中文意思）、原文里用到它们的句子、各题型数量与难度
pub fn vocab_questions_message(q: &QuestionsSpec) -> String {
    let words: Vec<String> = q
        .targets
        .iter()
        .map(|t| {
            match t
                .meaning
                .as_deref()
                .map(str::trim)
                .filter(|m| !m.is_empty())
            {
                Some(m) => format!("- {}（{}）", t.word, m),
                None => format!("- {}", t.word),
            }
        })
        .collect();
    // 只给用到这些词的原句（语境义题优先照抄）
    let sentences: Vec<String> = q
        .sentences
        .iter()
        .filter(|s| {
            q.targets
                .iter()
                .any(|t| crate::services::passage_rules::text_uses_forms(&s.en, &t.word, &t.forms))
        })
        .map(|s| format!("- {}", s.en.trim()))
        .collect();
    let difficulty = match q.spec.difficulty.as_str() {
        "basic" => "basic（基础）",
        "advanced" => "advanced（提高）",
        _ => "standard（标准）",
    };
    prompts::message(
        MessageTemplate::VocabQuestions,
        &[
            ("title", q.title),
            ("words", &words.join("\n")),
            ("sentences", &sentences.join("\n")),
            ("word_meaning", &q.spec.word_meaning.to_string()),
            ("word_context", &q.spec.word_context.to_string()),
            ("word_synonym", &q.spec.word_synonym.to_string()),
            ("word_fill", &q.spec.word_fill.to_string()),
            ("word_match", &q.spec.word_match.to_string()),
            ("difficulty", difficulty),
        ],
    )
}

/// 出一套词汇理解题（Rust 再校验：词是这篇的词汇、句子用到它、四个选项、正确释义不用这个词本身）
pub async fn generate_vocab_questions(
    paths: &AgentPaths,
    model: &AIModelConfig,
    profile: &PromptProfile,
    q: &QuestionsSpec<'_>,
    logger: &Logger,
    cancelled: impl Fn() -> bool,
) -> AppResult<GeneratedQuestionSet> {
    let run = run_task_cancellable(
        paths,
        &vocab_questions_task(profile),
        model,
        &vocab_questions_message(q),
        logger,
        cancelled,
        |_| {},
    )
    .await?;
    let submission = run
        .outcome
        .last_successful_call("submit_vocab_questions")
        .ok_or_else(|| AppError::ExternalServiceError("题目没有出好，请再试一次".to_string()))?;
    let set = passage_rules::vocab_questions_from_submission(
        &submission.details,
        q.targets,
        q.sentences,
        q.spec,
    )
    .map_err(|e| AppError::ExternalServiceError(format!("生成的题目不合格：{}，请再试一次", e)))?;
    logger.info(
        "PASSAGE",
        &format!(
            "vocab-questions 完成：model={} 题目 {} 用时 {:.1}s tokens={} retries={}",
            model.model_id,
            set.questions.len(),
            run.elapsed.as_secs_f64(),
            run.stats["tokens"]["total"],
            run.outcome.retries
        ),
    );
    Ok(set)
}

/// 一道开放题的作答（评分请求用）
pub struct OpenAnswer<'a> {
    pub question: &'a str,
    pub reference_answer: &'a str,
    pub rubric: &'a [String],
    pub answer: &'a str,
}

pub fn passage_grade_message(passage_text: &str, answers: &[OpenAnswer]) -> String {
    let blocks: Vec<String> = answers
        .iter()
        .enumerate()
        .map(|(i, a)| {
            format!(
                "第 {} 题：{}\n参考答案：{}\n评分要点：{}\n学生的回答：{}",
                i + 1,
                a.question,
                a.reference_answer,
                a.rubric.join("；"),
                if a.answer.trim().is_empty() {
                    "（空白）"
                } else {
                    a.answer.trim()
                }
            )
        })
        .collect();
    prompts::message(
        MessageTemplate::PassageGrade,
        &[("passage", passage_text), ("answers", &blocks.join("\n\n"))],
    )
}

/// 开放题评分：按题目顺序返回（得分, 评语, 改进示例），模型漏评的题为 None
pub async fn grade_open_answers(
    paths: &AgentPaths,
    model: &AIModelConfig,
    profile: &PromptProfile,
    passage_text: &str,
    answers: &[OpenAnswer<'_>],
    logger: &Logger,
) -> AppResult<Vec<Option<(i64, String, Option<String>)>>> {
    let run = run_task(
        paths,
        &passage_grade_task(profile),
        model,
        &passage_grade_message(passage_text, answers),
        logger,
        |_| {},
    )
    .await?;
    let submission = run
        .outcome
        .last_successful_call("submit_grade")
        .ok_or_else(|| AppError::ExternalServiceError("没有评出分数，请再试一次".to_string()))?;
    Ok(passage_rules::grades_from_submission(
        &submission.details,
        answers.len(),
    ))
}

/// 导入材料的逐句翻译：结构化结果经 submit_translation 交付（只回传译文，原文不经模型）
pub fn passage_translate_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "passage-translate",
        system_prompt: prompts::system_prompt(PromptTask::PassageTranslate, profile, &[]),
        tools: &["submit_translation"],
        default_thinking: "low",
    }
}

/// 一篇导入材料的翻译请求
pub struct TranslateSpec<'a> {
    /// 用户给的标题；为空时让模型起
    pub title: Option<&'a str>,
    pub sentences: &'a [String],
    /// 要不要挑重点词
    pub key_words: bool,
    /// 已有的标签名（让 AI 优先复用）
    pub tags: &'a [String],
}

pub fn passage_translate_message(spec: &TranslateSpec) -> String {
    let (title, sentences, key_words) = (spec.title, spec.sentences, spec.key_words);
    let numbered: Vec<String> = sentences
        .iter()
        .enumerate()
        .map(|(i, s)| format!("{}. {}", i + 1, s))
        .collect();
    prompts::message(
        MessageTemplate::PassageTranslate,
        &[
            ("count", &sentences.len().to_string()),
            ("title", title.unwrap_or("").trim()),
            ("key_words", if key_words { "yes" } else { "" }),
            ("sentences", &numbered.join("\n")),
            ("tags", &spec.tags.join("、")),
        ],
    )
}

/// 翻译一篇导入的材料（可取消）；Rust 再校验每句都有译文、重点词在原文里
pub async fn translate_passage(
    paths: &AgentPaths,
    model: &AIModelConfig,
    profile: &PromptProfile,
    spec: &TranslateSpec<'_>,
    logger: &Logger,
    cancelled: impl Fn() -> bool,
) -> AppResult<passage_rules::Translation> {
    let (sentences, key_words) = (spec.sentences, spec.key_words);
    let run = run_task_cancellable(
        paths,
        &passage_translate_task(profile),
        model,
        &passage_translate_message(spec),
        logger,
        cancelled,
        |_| {},
    )
    .await?;
    let submission = run
        .outcome
        .last_successful_call("submit_translation")
        .ok_or_else(|| AppError::ExternalServiceError("翻译没有完成，请再试一次".to_string()))?;
    let translation =
        passage_rules::translation_from_submission(&submission.details, sentences, key_words)
            .map_err(|e| {
                AppError::ExternalServiceError(format!("翻译不完整：{}，请再试一次", e))
            })?;
    logger.info(
        "PASSAGE",
        &format!(
            "passage-translate 完成：model={} 句子 {} 重点词 {} 用时 {:.1}s tokens={} retries={}",
            model.model_id,
            sentences.len(),
            translation.key_words.len(),
            run.elapsed.as_secs_f64(),
            run.stats["tokens"]["total"],
            run.outcome.retries
        ),
    );
    Ok(translation)
}

/// 视频：规划场景切分，结构化结果经 submit_video_plan 交付；有修改意见时提示词多一节「按意见修改」
pub fn video_plan_task(profile: &PromptProfile, feedback: bool) -> AgentTask {
    AgentTask {
        name: "video-plan",
        system_prompt: prompts::system_prompt(
            PromptTask::VideoPlan,
            profile,
            &[("feedback", if feedback { "yes" } else { "" })],
        ),
        tools: &["submit_video_plan"],
        // 判断场景边界需要通读全片
        default_thinking: "medium",
    }
}

/// 当前规划的一段：第一条与最后一条字幕的编号（从 1 开始）、标题
pub type CueRange = (usize, usize, String);

/// 一次切分规划的请求
pub struct VideoPlanSpec<'a> {
    pub duration_ms: i64,
    /// 这次要规划的字幕（长视频分块时只是其中一块）
    pub cues: &'a [crate::services::subtitle::Cue],
    /// `cues[0]` 在全片里的下标：编号 = offset + 1 起
    pub offset: usize,
    /// 全片字幕条数
    pub total: usize,
    /// 分块时：第几块、共几块（从 1 开始）
    pub part: Option<(usize, usize)>,
    pub requirements: &'a str,
    pub min_seconds: i64,
    pub max_seconds: i64,
    /// 已有的标签名（优先复用）
    pub tags: &'a [String],
    /// 按意见修改：当前规划（每段的字幕编号范围与标题，编号从 1 开始）与意见
    pub revise: Option<(&'a [CueRange], &'a str)>,
}

fn clock(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    format!("{:02}:{:02}.{}", s / 60, s % 60, (ms.max(0) % 1000) / 100)
}

pub fn video_plan_message(spec: &VideoPlanSpec) -> String {
    let cues: Vec<String> = spec
        .cues
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let zh = if c.zh.is_empty() {
                String::new()
            } else {
                format!(" / {}", c.zh)
            };
            // 「↳」：接着上一条说的同一句（字幕整理时 AI 断过句）
            let cont = if c.join == Some(true) { "↳ " } else { "" };
            format!(
                "{}. [{}–{}] {}{}{}",
                spec.offset + i + 1,
                clock(c.start_ms),
                clock(c.end_ms),
                cont,
                c.en,
                zh
            )
        })
        .collect();
    let (current, feedback) = match spec.revise {
        Some((ranges, feedback)) => (
            ranges
                .iter()
                .enumerate()
                .map(|(i, (first, last, title))| {
                    format!("第 {} 段：{}–{} {}", i + 1, first, last, title)
                })
                .collect::<Vec<_>>()
                .join("\n"),
            feedback.trim().to_string(),
        ),
        None => (String::new(), String::new()),
    };
    let part = match (spec.part, spec.cues.first(), spec.cues.last()) {
        (Some((k, n)), Some(first), Some(last)) => format!(
            "第 {k}/{n} 部分：第 {}–{} 条字幕（{}–{}）",
            spec.offset + 1,
            spec.offset + spec.cues.len(),
            clock(first.start_ms),
            clock(last.end_ms)
        ),
        _ => String::new(),
    };
    prompts::message(
        MessageTemplate::VideoPlan,
        &[
            ("duration", &clock(spec.duration_ms)),
            ("count", &spec.total.to_string()),
            ("part", &part),
            ("min_seconds", &spec.min_seconds.to_string()),
            ("max_seconds", &spec.max_seconds.to_string()),
            ("requirements", spec.requirements.trim()),
            ("tags", &spec.tags.join("、")),
            ("current", &current),
            ("feedback", &feedback),
            ("cues", &cues.join("\n")),
        ],
    )
}

/// 视频：整理字幕——判断每条是否接着上一条（断句，不依赖标点）并给缺中文的条目翻译，经 submit_subtitles 交付
pub fn subtitle_prepare_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "subtitle-prepare",
        system_prompt: prompts::system_prompt(PromptTask::SubtitlePrepare, profile, &[]),
        tools: &["submit_subtitles"],
        default_thinking: "low",
    }
}

/// 一块连续的字幕；`previous` 是这块前面的一条（判断第 1 条是否接着它）
pub fn subtitle_prepare_message(
    cues: &[crate::services::subtitle::Cue],
    previous: Option<&crate::services::subtitle::Cue>,
) -> String {
    let lines: Vec<String> = cues
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let zh = if c.zh.trim().is_empty() {
                String::new()
            } else {
                format!(" / {}", c.zh.trim())
            };
            format!("{}. [{}] {}{}", i + 1, clock(c.start_ms), c.en.trim(), zh)
        })
        .collect();
    prompts::message(
        MessageTemplate::SubtitlePrepare,
        &[
            ("count", &cues.len().to_string()),
            (
                "previous",
                &previous
                    .map(|p| format!("[{}] {}", clock(p.start_ms), p.en.trim()))
                    .unwrap_or_default(),
            ),
            ("cues", &lines.join("\n")),
        ],
    )
}

/// `submit_subtitles` → 每条（是否接着上一条, 中文）；条数或编号不对时报错（这一块重试）
pub fn subtitles_from_submission(
    details: &Value,
    count: usize,
) -> Result<Vec<(bool, String)>, String> {
    let items = details["items"].as_array().ok_or("缺少 items")?;
    if items.len() != count {
        return Err(format!("条数不对：要 {count} 条，交回 {} 条", items.len()));
    }
    items
        .iter()
        .enumerate()
        .map(|(i, it)| {
            if it["index"].as_u64() != Some(i as u64 + 1) {
                return Err(format!("第 {} 项编号不对", i + 1));
            }
            Ok((
                it["join"].as_bool().unwrap_or(false),
                it["zh"].as_str().unwrap_or_default().trim().to_string(),
            ))
        })
        .collect()
}

/// 整理一块字幕（可取消）
pub async fn prepare_subtitles(
    paths: &AgentPaths,
    model: &AIModelConfig,
    profile: &PromptProfile,
    cues: &[crate::services::subtitle::Cue],
    previous: Option<&crate::services::subtitle::Cue>,
    logger: &Logger,
    cancelled: impl Fn() -> bool,
) -> AppResult<Vec<(bool, String)>> {
    let run = run_task_cancellable(
        paths,
        &subtitle_prepare_task(profile),
        model,
        &subtitle_prepare_message(cues, previous),
        logger,
        cancelled,
        |_| {},
    )
    .await?;
    let submission = run
        .outcome
        .last_successful_call("submit_subtitles")
        .ok_or_else(|| AppError::ExternalServiceError("字幕没有整理好，请再试一次".to_string()))?;
    subtitles_from_submission(&submission.details, cues.len())
        .map_err(AppError::ExternalServiceError)
}

// ==================== 词汇本：词汇需求的建议 ====================

/// 按词汇本的场景给 4–6 条词汇需求（场景下的子话题），经 submit_topic_suggestions 交付
pub fn vocab_suggest_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "vocab-suggest",
        system_prompt: prompts::system_prompt(PromptTask::VocabSuggest, profile, &[]),
        tools: &["submit_topic_suggestions"],
        default_thinking: "low",
    }
}

/// 场景 + 已有单词（节选，最多 80 个）+ 已经给过的建议（换一批时不重复）
pub fn vocab_suggest_message(scene: &str, existing: &[String], exclude: &[String]) -> String {
    let sample: Vec<&str> = existing.iter().take(80).map(String::as_str).collect();
    prompts::message(
        MessageTemplate::VocabSuggest,
        &[
            ("scene", scene.trim()),
            ("existing", &sample.join(", ")),
            ("count", &existing.len().to_string()),
            ("exclude", &exclude.join("；")),
        ],
    )
}

/// 生成词汇需求的建议（去空白、去重，最多 6 条）
pub async fn suggest_vocab_topics(
    paths: &AgentPaths,
    model: &AIModelConfig,
    profile: &PromptProfile,
    message: &str,
    logger: &Logger,
) -> AppResult<Vec<String>> {
    run_suggestions(paths, &vocab_suggest_task(profile), model, message, logger).await
}

/// 短文场景的建议：贴合词汇本场景、能用上这些词，经 submit_topic_suggestions 交付
pub fn passage_scene_suggest_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "passage-scene-suggest",
        system_prompt: prompts::system_prompt(PromptTask::PassageSceneSuggest, profile, &[]),
        tools: &["submit_topic_suggestions"],
        default_thinking: "low",
    }
}

/// 词汇本场景 + 要用的单词（节选，最多 60 个）+ 已经给过的建议
pub fn passage_scene_suggest_message(scene: &str, words: &[String], exclude: &[String]) -> String {
    let sample: Vec<&str> = words.iter().take(60).map(String::as_str).collect();
    prompts::message(
        MessageTemplate::PassageSceneSuggest,
        &[
            ("scene", scene.trim()),
            ("words", &sample.join(", ")),
            ("count", &words.len().to_string()),
            ("exclude", &exclude.join("；")),
        ],
    )
}

/// 生成短文场景的建议（去空白、去重，最多 6 条）
pub async fn suggest_passage_scenes(
    paths: &AgentPaths,
    model: &AIModelConfig,
    profile: &PromptProfile,
    message: &str,
    logger: &Logger,
) -> AppResult<Vec<String>> {
    run_suggestions(
        paths,
        &passage_scene_suggest_task(profile),
        model,
        message,
        logger,
    )
    .await
}

pub fn passage_target_words_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "passage-target-words",
        system_prompt: prompts::system_prompt(PromptTask::PassageTargetWords, profile, &[]),
        tools: &["submit_target_words"],
        default_thinking: "low",
    }
}

/// 重新挑选目标词的用户消息
pub struct TargetWordsSpec<'a> {
    pub title: &'a str,
    /// 编号的原文
    pub text: &'a str,
    /// 最多挑几个
    pub count: usize,
    /// 挑词偏好（难度、常用程度；空 = 不限）
    pub pick_prefs: &'a str,
    /// 来源词汇本里、原文也用到的词（已按学习情况筛过）
    pub book_words: &'a [String],
    pub current: &'a [String],
    /// 用户的补充要求
    pub instruction: &'a str,
}

pub fn passage_target_words_message(spec: &TargetWordsSpec) -> String {
    prompts::message(
        MessageTemplate::PassageTargetWords,
        &[
            ("title", spec.title.trim()),
            ("text", spec.text.trim()),
            ("count", &spec.count.to_string()),
            ("pick_prefs", spec.pick_prefs),
            ("book_words", &spec.book_words.join(", ")),
            ("current", &spec.current.join(", ")),
            ("instruction", spec.instruction.trim()),
        ],
    )
}

/// 从原文里重新挑选目标词 →（原形, 中文意思, 词组在原文里的写法）；只留原文里确实出现的
pub async fn suggest_target_words(
    paths: &AgentPaths,
    model: &AIModelConfig,
    profile: &PromptProfile,
    message: &str,
    full_text: &str,
    logger: &Logger,
) -> AppResult<Vec<(String, String, Vec<String>)>> {
    let run = run_task(
        paths,
        &passage_target_words_task(profile),
        model,
        message,
        logger,
        |_| {},
    )
    .await?;
    let submission = run
        .outcome
        .last_successful_call("submit_target_words")
        .ok_or_else(|| AppError::ExternalServiceError("没有挑出词汇，请再试一次".to_string()))?;
    let words = crate::services::passage_rules::vocab_from_submission(
        submission.details.get("words"),
        full_text,
        crate::services::passage_rules::MAX_SUGGESTED_TARGETS,
    );
    if words.is_empty() {
        return Err(AppError::ExternalServiceError(
            "没有在原文里挑出词汇，请再试一次".to_string(),
        ));
    }
    Ok(words)
}

/// 跑一次「给建议」任务（submit_topic_suggestions），整理成最多 6 条不重复的建议
async fn run_suggestions(
    paths: &AgentPaths,
    task: &AgentTask,
    model: &AIModelConfig,
    message: &str,
    logger: &Logger,
) -> AppResult<Vec<String>> {
    let run = run_task(paths, task, model, message, logger, |_| {}).await?;
    let submission = run
        .outcome
        .last_successful_call("submit_topic_suggestions")
        .ok_or_else(|| AppError::ExternalServiceError("没有想出建议，请再试一次".to_string()))?;
    let mut out: Vec<String> = Vec::new();
    for s in submission.details["suggestions"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if let Some(text) = s.as_str().map(str::trim).filter(|t| !t.is_empty()) {
            if !out.iter().any(|x| x == text) {
                out.push(text.chars().take(36).collect());
            }
        }
    }
    out.truncate(6);
    Ok(out)
}

/// 视频：切分要求的建议（4–6 条，贴合字幕内容），经 submit_plan_suggestions 交付
pub fn video_suggest_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "video-suggest",
        system_prompt: prompts::system_prompt(PromptTask::VideoSuggest, profile, &[]),
        tools: &["submit_plan_suggestions"],
        default_thinking: "low",
    }
}

/// 给 AI 看的字幕（较长的视频是均匀抽取的一部分）
pub fn video_suggest_message(
    cues: &[&crate::services::subtitle::Cue],
    total: usize,
    duration_ms: i64,
    exclude: &[String],
) -> String {
    let lines: Vec<String> = cues
        .iter()
        .map(|c| {
            let zh = if c.zh.is_empty() {
                String::new()
            } else {
                format!(" / {}", c.zh)
            };
            format!("[{}] {}{}", clock(c.start_ms), c.en, zh)
        })
        .collect();
    let sampled = if cues.len() < total {
        cues.len().to_string()
    } else {
        String::new()
    };
    prompts::message(
        MessageTemplate::VideoSuggest,
        &[
            ("duration", &clock(duration_ms)),
            ("count", &total.to_string()),
            ("sampled", &sampled),
            ("cues", &lines.join("\n")),
            ("exclude", &exclude.join("；")),
        ],
    )
}

/// 生成切分要求的建议
pub async fn suggest_video_requirements(
    paths: &AgentPaths,
    model: &AIModelConfig,
    profile: &PromptProfile,
    message: &str,
    logger: &Logger,
) -> AppResult<Vec<String>> {
    let run = run_task(
        paths,
        &video_suggest_task(profile),
        model,
        message,
        logger,
        |_| {},
    )
    .await?;
    let submission = run
        .outcome
        .last_successful_call("submit_plan_suggestions")
        .ok_or_else(|| AppError::ExternalServiceError("没有想出建议，请再试一次".to_string()))?;
    let mut out: Vec<String> = Vec::new();
    for s in submission.details["suggestions"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if let Some(text) = s.as_str().map(str::trim).filter(|t| !t.is_empty()) {
            if !out.iter().any(|x| x == text) {
                out.push(text.chars().take(40).collect());
            }
        }
    }
    out.truncate(6);
    Ok(out)
}

/// 规划切分（可取消），返回 submit_video_plan 的原始提交（由 services::video_plan 换算与校正）
pub async fn plan_video(
    paths: &AgentPaths,
    model: &AIModelConfig,
    profile: &PromptProfile,
    spec: &VideoPlanSpec<'_>,
    logger: &Logger,
    cancelled: impl Fn() -> bool,
) -> AppResult<Value> {
    let run = run_task_cancellable(
        paths,
        &video_plan_task(profile, spec.revise.is_some()),
        model,
        &video_plan_message(spec),
        logger,
        cancelled,
        |_| {},
    )
    .await?;
    let submission = run
        .outcome
        .last_successful_call("submit_video_plan")
        .ok_or_else(|| AppError::ExternalServiceError("没有规划出切分，请再试一次".to_string()))?;
    logger.info(
        "VIDEO",
        &format!(
            "video-plan 完成：model={} 字幕 {} 条 用时 {:.1}s tokens={} retries={}",
            model.model_id,
            spec.cues.len(),
            run.elapsed.as_secs_f64(),
            run.stats["tokens"]["total"],
            run.outcome.retries
        ),
    );
    Ok(submission.details.clone())
}

// ==================== 句子分析 ====================

pub fn sentence_analyze_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "sentence-analyze",
        system_prompt: prompts::system_prompt(PromptTask::SentenceAnalyze, profile, &[]),
        tools: &["submit_sentence_analysis"],
        // 准确性靠提示词里的规则与交卷校验；medium 时 MiniMax 等模型要想二三十秒，学习者在等着看
        default_thinking: "low",
    }
}

/// 要分析的句子与它的上下文
pub struct SentenceContext<'a> {
    pub sentence: &'a str,
    pub zh: &'a str,
    pub title: &'a str,
    pub before: &'a str,
    pub after: &'a str,
    pub targets: &'a [String],
}

pub fn sentence_analyze_message(c: &SentenceContext<'_>) -> String {
    prompts::message(
        MessageTemplate::SentenceAnalyze,
        &[
            ("sentence", c.sentence.trim()),
            ("zh", c.zh.trim()),
            ("title", c.title.trim()),
            ("before", c.before.trim()),
            ("after", c.after.trim()),
            ("targets", &c.targets.join(", ")),
        ],
    )
}

/// 分析一句话，返回 submit_sentence_analysis 的原始提交（由 services::sentence_analysis 校正）
pub async fn analyze_sentence(
    paths: &AgentPaths,
    model: &AIModelConfig,
    profile: &PromptProfile,
    context: &SentenceContext<'_>,
    logger: &Logger,
) -> AppResult<Value> {
    let run = run_task(
        paths,
        &sentence_analyze_task(profile),
        model,
        &sentence_analyze_message(context),
        logger,
        |_| {},
    )
    .await?;
    let submission = run
        .outcome
        .last_successful_call("submit_sentence_analysis")
        .ok_or_else(|| AppError::ExternalServiceError("没有分析出来，请再试一次".to_string()))?;
    Ok(submission.details.clone())
}

// ==================== 场景片段讲解 ====================

pub fn clip_guide_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "clip-guide",
        system_prompt: prompts::system_prompt(PromptTask::ClipGuide, profile, &[]),
        tools: &[],
        // 要先理清内容结构再逐段讲，讲解较长；流式显示，生成后保存，不必为速度压低思考
        default_thinking: "medium",
    }
}

/// 讲解请求：片段标题、逐句台词（英文 + 中文）、正在学的词汇
/// `source`：片段出自的视频名（切分时记下的，可能只是文件名）；让讲解知道是什么片子，不去猜（D84 回归：曾把电影说成蜜蜂动画）
pub fn clip_guide_message(
    title: &str,
    source: &str,
    lines: &[(String, String)],
    targets: &[String],
) -> String {
    let lines = lines
        .iter()
        .enumerate()
        .map(|(i, (en, zh))| {
            if zh.trim().is_empty() {
                format!("{}. {}", i + 1, en.trim())
            } else {
                format!("{}. {}（{}）", i + 1, en.trim(), zh.trim())
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    prompts::message(
        MessageTemplate::ClipGuide,
        &[
            ("title", title.trim()),
            ("source", source.trim()),
            ("lines", &lines),
            ("targets", &targets.join(", ")),
        ],
    )
}

/// 生成片段讲解（Markdown）；`on_delta` 收到流式文本增量
pub async fn clip_guide(
    paths: &AgentPaths,
    model: &AIModelConfig,
    profile: &PromptProfile,
    message: &str,
    logger: &Logger,
    mut on_delta: impl FnMut(&str),
) -> AppResult<String> {
    let run = run_task(
        paths,
        &clip_guide_task(profile),
        model,
        message,
        logger,
        |event| {
            if let AgentEvent::TextDelta(delta) = event {
                on_delta(delta);
            }
        },
    )
    .await?;
    let content = clean_markdown(&run.outcome.text);
    // 只有一两句台词的片段讲解也短：门槛不能太高，不然总是失败
    if content.chars().count() < 120 {
        logger.warn(
            "CLIP_GUIDE",
            "片段讲解太短，没有采用",
            Some(&format!("正文 {} 字", content.chars().count())),
        );
        return Err(AppError::ExternalServiceError(
            "老师没有讲出来，请再试一次".to_string(),
        ));
    }
    logger.info(
        "CLIP_GUIDE",
        &format!(
            "片段讲解已生成：{} 字，用时 {:.1}s",
            content.chars().count(),
            run.elapsed.as_secs_f64()
        ),
    );
    Ok(content)
}

/// 素材阅读（多模态素材 B2）：pi 在素材的工作目录里自主读取（文字层 / 页面图片 / 图片 / 文本），交回 `submit_material`
pub fn material_read_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "material-read",
        system_prompt: prompts::system_prompt(PromptTask::MaterialRead, profile, &[]),
        tools: &[
            "list_material",
            "read_pdf_text",
            "view_pdf_page",
            "view_image",
            "read_text",
            "submit_material",
        ],
        // 版面理解与对应关系要准确
        default_thinking: "medium",
    }
}

/// 运行素材阅读任务，返回 `submit_material` 的原始提交（由 `services::material_read` 核对）
#[allow(clippy::too_many_arguments)]
pub async fn read_material(
    paths: &AgentPaths,
    model: &AIModelConfig,
    profile: &PromptProfile,
    workspace: &TaskWorkspace,
    message: &str,
    logger: &Logger,
    cancelled: impl Fn() -> bool,
    on_event: impl FnMut(&AgentEvent),
) -> AppResult<Value> {
    let run = run_task_in(
        paths,
        &material_read_task(profile),
        model,
        message,
        logger,
        Some(workspace),
        cancelled,
        on_event,
    )
    .await?;
    let submission = run
        .outcome
        .last_successful_call("submit_material")
        .ok_or_else(|| {
            AppError::ExternalServiceError("没有读出这份素材的内容，请再试一次".to_string())
        })?;
    Ok(submission.details.clone())
}

/// 设置页「测试」：经 agent 走真实调用链（含思考档 / 额外参数），返回模型回复与用量
pub async fn test_model(
    paths: &AgentPaths,
    model: &AIModelConfig,
    text: &str,
    logger: &Logger,
) -> AppResult<(String, Value)> {
    let task = AgentTask {
        name: "model-test",
        system_prompt: prompts::model_test_system().trim().to_string(),
        tools: &[],
        default_thinking: "low",
    };
    let run = run_task(paths, &task, model, text, logger, |_| {}).await?;
    let reply = run.outcome.text.trim().to_string();
    if reply.is_empty() {
        return Err(AppError::ExternalServiceError(
            "没有得到回答，请再试一次".to_string(),
        ));
    }
    Ok((reply, run.stats))
}

#[cfg(test)]
mod tests {
    #[test]
    fn attempt_message_lists_each_question_with_given_and_correct_answers() {
        use crate::types::passage::{Passage, PassageAttempt, QuestionSet};
        let passage: Passage = serde_json::from_value(serde_json::json!({
            "id": 1, "title": "A Rainy Day", "targetWords": [], "scene": null, "sources": [],
            "level": "a2", "wordCount": 12, "modelName": null, "createdAt": "", "questionSets": [],
            "origin": "generated", "sourceLabel": null, "tags": [],
            "sentences": [
                { "en": "It rained all day.", "zh": "下了一整天雨。" },
                { "en": "We stayed inside and read.", "zh": "我们待在屋里看书。" }
            ]
        }))
        .unwrap();
        let q = |id: i64, kind: &str, stem: &str, options: &[&str], answer: &str| {
            serde_json::json!({ "id": id, "kind": kind, "stem": stem, "options": options, "answer": answer,
                "explanation": "看第二句。", "referenceAnswer": null, "rubric": [], "sentenceIndex": 1, "word": null, "stemZh": null })
        };
        let set: QuestionSet = serde_json::from_value(serde_json::json!({
            "id": 1, "passageId": 1, "name": "", "mode": "reading", "modelName": null, "createdAt": "", "clozeBank": [],
            "spec": { "cloze": 1, "choice": 1, "trueFalse": 1, "open": 0, "difficulty": "standard" },
            "questions": [
                q(10, "cloze", "inside", &[], "inside"),
                q(11, "choice", "What did they do?", &["Played outside", "Read books", "Slept"], "1"),
                q(12, "true_false", "It was sunny.", &[], "false")
            ]
        }))
        .unwrap();
        let attempt: PassageAttempt = serde_json::from_value(serde_json::json!({
            "id": 5, "setId": 1, "passageId": 1, "planId": null, "scheduleId": null, "mode": "reading", "status": "completed",
            "clozeResults": [{ "questionId": 10, "answer": "inside", "given": "outside", "correct": false }],
            "questionResults": [
                { "questionId": 11, "given": "0", "correct": false, "score": null, "feedback": null, "suggestion": null },
                { "questionId": 12, "given": "false", "correct": true, "score": null, "feedback": null, "suggestion": null }
            ],
            "objectiveCorrect": 1, "objectiveTotal": 3, "openScore": null, "openTotal": null, "gradingError": null,
            "activeTime": 0, "startedAt": "", "completedAt": null
        }))
        .unwrap();
        let text = super::attempt_tutor_message(&passage, &set, &attempt, &[], "点评一下");
        assert!(text.contains("客观题答对 1/3"));
        assert!(text.contains("第 1 题（选词填空）✗"));
        assert!(text.contains("所在句子：We stayed inside and read."));
        assert!(text.contains("学生填的：outside"));
        assert!(text.contains("正确答案：B. Read books"));
        assert!(text.contains("学生选的：A. Played outside"));
        assert!(text.contains("第 3 题（判断） ✓"));
        assert!(text.contains("学生答：错"));
        assert!(text.contains("题目讲解：看第二句。"));
        assert!(!text.contains("{{"));
    }

    #[test]
    fn generated_words_keep_new_words_and_phrases() {
        let details = serde_json::json!({ "words": [
            { "word": "climate", "pos": "n.", "translation": "气候" },
            { "word": "Climate", "pos": "n.", "translation": "气候" },
            { "word": "climate  change", "pos": "n.", "translation": "气候变化" },
            { "word": "recycle", "pos": "v.", "translation": "回收" },
            { "word": "CO2", "pos": "n.", "translation": "二氧化碳" },
            { "word": "eco-friendly", "pos": "adj.", "translation": "环保的" },
            { "word": "Earth", "pos": "n.", "translation": "地球" },
            { "word": "carbon", "pos": "n.", "translation": "碳" }
        ]});
        let existing: HashSet<String> = ["recycle".to_string()].into_iter().collect();
        let words = generated_from_submission(&details, &existing, 3);
        let got: Vec<&str> = words.iter().map(|w| w.word.as_str()).collect();
        // 词组也保留（D45），空白归一
        assert_eq!(got, vec!["climate", "climate change", "eco-friendly"]);
        assert!(words.iter().all(|w| w.frequency == 1));
        assert_eq!(words[0].meaning.as_deref(), Some("气候"));
    }

    #[test]
    fn passage_tutor_message_carries_lines_guide_and_question() {
        let lines = vec![
            ("Hello there.".to_string(), "你好。".to_string()),
            ("Bye.".to_string(), String::new()),
        ];
        let text = passage_tutor_message(
            "Greeting",
            &lines,
            &["hello".to_string()],
            "## 讲了什么\n打招呼",
            &[],
            "这段讲什么？",
        );
        assert!(text.contains("1. Hello there.（你好。）") && text.contains("2. Bye."));
        assert!(
            text.contains("学习者正在学的词汇：hello")
                && text.contains("打招呼")
                && text.contains("这段讲什么？")
        );
        assert!(!text.contains("{{"));
        // 没有讲解时整段省略
        assert!(!passage_tutor_message("", &lines, &[], "", &[], "q").contains("内容讲解"));
        // 太长的台词截断
        let long: Vec<(String, String)> = (0..2000)
            .map(|i| (format!("Sentence number {} is here.", i), String::new()))
            .collect();
        let text = passage_tutor_message("", &long, &[], "", &[], "q");
        assert!(text.contains("后面还有") && text.chars().count() < MAX_PASSAGE_TUTOR_CHARS + 500);
    }

    use super::*;
    use serde_json::json;

    #[test]
    fn submission_is_grounded_in_text_and_frequencies_are_deterministic() {
        let text = "The cat sat on the mat. The cat is happy.";
        let details = json!({ "words": [
            { "word": "Cat", "frequency": 5, "pos": "n.", "translation": "猫" },
            { "word": "cat", "frequency": 2, "pos": "n.", "translation": "猫" },
            { "word": "the", "frequency": 3, "pos": "art.", "translation": "这" },
            { "word": "dog", "frequency": 1, "pos": "n.", "translation": "狗" },
            { "word": "happy", "frequency": 1, "pos": "adj.", "translation": " " }
        ]});
        let words = words_from_submission(&details, text, "focus");
        let summary: Vec<(String, i32, Option<String>)> = words
            .iter()
            .map(|w| (w.word.clone(), w.frequency, w.meaning.clone()))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("cat".to_string(), 2, Some("猫".to_string())),
                ("happy".to_string(), 1, None),
            ]
        );
        // 专有名词保留首字母大写，其它大小写形式归一为小写
        let names = words_from_submission(
            &json!({ "words": [
                { "word": "Lily", "pos": "n.", "translation": "莉莉" },
                { "word": "HAPPY", "pos": "adj.", "translation": "快乐的" }
            ]}),
            "Lily is happy. LILY!",
            "focus",
        );
        let forms: Vec<(&str, i32)> = names
            .iter()
            .map(|w| (w.word.as_str(), w.frequency))
            .collect();
        assert_eq!(forms, vec![("Lily", 2), ("happy", 1)]);
        // 全部模式保留功能词
        assert!(words_from_submission(&details, text, "all")
            .iter()
            .any(|w| w.word == "the" && w.frequency == 3));
    }

    #[test]
    fn task_prompt_contains_mode_rules_and_tools() {
        let focus = extract_words_task(&PromptProfile::default(), "focus");
        assert!(focus.system_prompt.contains("重点模式"));
        assert!(focus.system_prompt.contains("tokenize_text"));
        assert!(!focus.system_prompt.contains("{{"));
        assert_eq!(focus.tools, &["tokenize_text", "submit_words"]);
        assert!(extract_words_task(&PromptProfile::default(), "all")
            .system_prompt
            .contains("全部模式"));
    }

    /// 真实调用（花费 token，默认不跑）：
    /// `REDLARK_E2E_MOONSHOT_KEY=<key> cargo test agent::tasks::tests::real_extraction -- --ignored --nocapture`
    /// sidecar 默认取 target/debug/redlark-agent（cargo build 时由 tauri-build 复制），可用 REDLARK_AGENT_BIN 覆盖。
    #[tokio::test]
    #[ignore]
    async fn real_extraction_with_kimi_k3() {
        let key = std::env::var("REDLARK_E2E_MOONSHOT_KEY").expect("需要 REDLARK_E2E_MOONSHOT_KEY");
        let model: AIModelConfig = serde_json::from_value(json!({
            "id": 1, "name": "kimi-k3", "displayName": "Kimi K3", "modelId": "kimi-k3",
            "description": null, "maxTokens": 32000, "temperature": 1.0,
            "isActive": true, "isDefault": true, "createdAt": "", "updatedAt": "",
            "provider": { "id": 2, "name": "moonshot", "displayName": "月之暗面", "baseUrl": "https://api.moonshot.cn/v1",
                "apiKey": key, "description": null, "piProvider": "moonshotai-cn", "api": "openai-completions",
                "isActive": true, "createdAt": "", "updatedAt": "" }
        }))
        .unwrap();
        let program = std::env::var_os("REDLARK_AGENT_BIN")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("target/debug/redlark-agent")
            });
        let root = std::env::temp_dir().join(format!("redlark-agent-e2e-{}", uuid::Uuid::new_v4()));
        let paths = AgentPaths {
            program,
            root: root.clone(),
        };
        let logger = crate::test_support::test_logger();
        let text =
            "Tom has a little red kite. Every Sunday he runs to the park with his sister Lily. \
                    The wind is strong, so the kite flies high above the trees.";
        let started = Instant::now();
        let result = extract_words(
            &paths,
            &model,
            &PromptProfile::default(),
            "",
            text,
            "focus",
            &[],
            &logger,
        )
        .await
        .unwrap();
        let words: Vec<_> = result
            .words
            .iter()
            .map(|w| (w.word.as_str(), w.frequency))
            .collect();
        println!("{:.1}s {:?}", started.elapsed().as_secs_f64(), words);
        assert!(words.contains(&("kite", 2)));
        assert!(words.contains(&("Lily", 1)) && words.contains(&("Sunday", 1)));
        assert!(!words.iter().any(|(w, _)| *w == "the" || *w == "is"));
        assert!(result.words.iter().all(|w| w.meaning.is_some()));
        // 运行目录在进程结束后已清理
        assert!(
            std::fs::read_dir(root.join("runs"))
                .map(|d| d.count())
                .unwrap_or(0)
                == 0
        );
        let _ = std::fs::remove_dir_all(root);
    }

    /// 真实调用（花费 token，默认不跑）：
    fn sample_word() -> Word {
        Word {
            id: 1,
            word: "cake".into(),
            meaning: "蛋糕".into(),
            description: None,
            ipa: Some("/keɪk/".into()),
            syllables: Some("cake".into()),
            phonics_segments: None,
            image_path: None,
            audio_path: None,
            part_of_speech: Some("n.".into()),
            category_id: None,
            word_book_id: Some(1),
            pos_abbreviation: Some("n.".into()),
            pos_english: Some("Noun".into()),
            pos_chinese: Some("名词".into()),
            phonics_rule: Some("VCE Pattern | 魔法e规则".into()),
            analysis_explanation: Some("结尾的 e 不发音，让 a 读长音 /eɪ/。".into()),
            kind: "word".to_string(),
            phrase_type: None,
            separable: false,
            examples: vec![
                WordExample {
                    sentence: "I like cake.".into(),
                    translation: "我喜欢蛋糕。".into(),
                },
                WordExample {
                    sentence: "We eat cake on my birthday.".into(),
                    translation: "我们在我生日那天吃蛋糕。".into(),
                },
            ],
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    #[test]
    fn explain_message_carries_word_facts_and_examples() {
        let message = explain_word_message(&sample_word(), "");
        for needle in [
            "单词：cake",
            "中文释义：蛋糕",
            "词性：名词",
            "音标：/keɪk/",
            "拼读规则：VCE",
            "1. I like cake. —— 我喜欢蛋糕。",
        ] {
            assert!(message.contains(needle), "缺少 {needle}：{message}");
        }
        let mut bare = sample_word();
        bare.ipa = Some("  ".into());
        bare.examples.clear();
        let message = explain_word_message(&bare, "");
        assert!(!message.contains("音标") && !message.contains("已有例句"));
        let task = explain_word_task(&PromptProfile::default());
        assert!(task.tools.is_empty());
        assert!(task.system_prompt.contains("读懂例句") && task.system_prompt.contains("想一想"));
    }

    /// 词汇本场景放在用户消息最前面；没有场景时消息与原来一致
    #[test]
    fn book_scene_leads_every_word_message() {
        let scene = crate::prompts::book_scene(
            "出国旅行",
            "出国旅行常用词：机场、海关、酒店、问路",
            &["旅行".to_string()],
        );
        assert!(scene.starts_with("【词汇本场景】\n词汇本：出国旅行\n场景说明：出国旅行常用词"));
        assert!(scene.contains("主题标签：旅行") && scene.contains("一词多义时选这个场景里的意思"));
        assert!(crate::prompts::book_scene("", " ", &[]).is_empty());
        // 没有描述和标签时只写标题
        let title_only = crate::prompts::book_scene("出国旅行", "", &[]);
        assert!(!title_only.contains("场景说明") && !title_only.contains("主题标签"));

        let word = sample_word();
        let explain = explain_word_message(&word, &scene);
        assert!(explain.starts_with(&scene));
        assert!(explain.contains("请为下面这个单词写一份讲解：\n单词：cake"));
        assert!(explain_word_message(&word, "").starts_with("请为下面这个单词写一份讲解："));
        assert!(word_tutor_message(&word, &scene, None, &[], "hi").starts_with(&scene));
        assert!(word_examples_message(&word, ExampleMode::Append, &scene).starts_with(&scene));

        let extract = prompts::message(
            MessageTemplate::ExtractWords,
            &[("scene", &scene), ("text", "Show your passport.")],
        );
        assert!(extract.starts_with(&scene) && extract.ends_with("文本：\nShow your passport."));
        let generate = prompts::message(
            MessageTemplate::GenerateWords,
            &[
                ("scene", &scene),
                ("intent", "海关"),
                ("count", "10"),
                ("existing", ""),
            ],
        );
        assert!(generate.contains("子话题") && generate.contains("学习意图：海关"));
        assert!(!generate.contains("已有单词"));
        let plain = prompts::message(
            MessageTemplate::GenerateWords,
            &[("intent", "海关"), ("count", "10"), ("existing", "")],
        );
        assert!(plain.starts_with("学习意图：海关"));
    }

    /// 生成 / 提取时定好的释义随单词传给拼读分析（大小写不敏感，只列这一批里的词）
    #[test]
    fn phonics_message_carries_scene_and_confirmed_meanings() {
        let context = PhonicsContext {
            scene: crate::prompts::book_scene("出国旅行", "机场与海关", &[]),
            meanings: [("customs".to_string(), "海关".to_string())]
                .into_iter()
                .collect(),
        };
        let words = vec!["Customs".to_string(), "passport".to_string()];
        assert_eq!(context.hint_lines(&words), "Customs：海关");
        let message = prompts::message(
            MessageTemplate::PhonicsBatch,
            &[
                ("scene", &context.scene),
                ("count", "2"),
                ("words", &words.join(", ")),
                ("hints", &context.hint_lines(&words)),
            ],
        );
        assert!(message.starts_with("【词汇本场景】"));
        assert!(message.contains("请分析以下 2 个单词：\nCustoms, passport"));
        assert!(message.ends_with("例句也用这个意思）：\nCustoms：海关"));
        let plain = prompts::message(
            MessageTemplate::PhonicsBatch,
            &[("count", "1"), ("words", "cake"), ("hints", "")],
        );
        assert_eq!(plain, "请分析以下 1 个单词：\ncake");
    }

    #[test]
    fn markdown_wrapper_fences_are_removed() {
        assert_eq!(
            clean_markdown("```markdown\n## 标题\n内容\n```"),
            "## 标题\n内容"
        );
        assert_eq!(clean_markdown("```\n## A\n```\n"), "## A");
        // 正文中间的代码块保留
        let body = "## A\n```\ncode\n```\n结尾";
        assert_eq!(clean_markdown(body), body);
    }

    /// `REDLARK_E2E_MOONSHOT_KEY=<key> cargo test agent::tasks::tests::real_explain -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn real_explain_word_with_kimi_k3() {
        let key = std::env::var("REDLARK_E2E_MOONSHOT_KEY").expect("需要 REDLARK_E2E_MOONSHOT_KEY");
        let model: AIModelConfig = serde_json::from_value(json!({
            "id": 1, "name": "kimi-k3", "displayName": "Kimi K3", "modelId": "kimi-k3",
            "description": null, "maxTokens": 32000, "temperature": 1.0,
            "isActive": true, "isDefault": true, "createdAt": "", "updatedAt": "",
            "provider": { "id": 2, "name": "moonshot", "displayName": "月之暗面", "baseUrl": "https://api.moonshot.cn/v1",
                "apiKey": key, "description": null, "piProvider": "moonshotai-cn", "api": "openai-completions",
                "isActive": true, "createdAt": "", "updatedAt": "" }
        }))
        .unwrap();
        let program = std::env::var_os("REDLARK_AGENT_BIN")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("target/debug/redlark-agent")
            });
        let root = std::env::temp_dir().join(format!("redlark-agent-e2e-{}", uuid::Uuid::new_v4()));
        let paths = AgentPaths {
            program,
            root: root.clone(),
        };
        let logger = crate::test_support::test_logger();
        let started = Instant::now();
        let mut streamed = String::new();
        let reply = explain_word(
            &paths,
            &model,
            &PromptProfile::default(),
            "",
            &sample_word(),
            &logger,
            |d| streamed.push_str(d),
        )
        .await
        .unwrap();
        println!(
            "{:.1}s chars={} follow_ups={:?}\n{}",
            started.elapsed().as_secs_f64(),
            reply.content.chars().count(),
            reply.follow_ups,
            reply.content
        );
        assert!(streamed.len() > 1, "应收到流式增量");
        assert!(reply.content.contains("## "));
        assert!(
            !streamed.contains(follow_up::FOLLOW_UP_MARKER) && !reply.content.contains("追问>>>")
        );
        assert!(!reply.follow_ups.is_empty(), "应给出推荐追问");

        // 答疑：带上讲解与对话，回答后推荐的追问不重复已问过的问题
        let question = "为什么 cake 结尾的 e 不发音？";
        let message = word_tutor_message(&sample_word(), "", Some(&reply.content), &[], question);
        let mut tutor_streamed = String::new();
        let answer = ask_tutor(
            &paths,
            &model,
            &PromptProfile::default(),
            &message,
            &logger,
            &[question],
            |d| tutor_streamed.push_str(d),
        )
        .await
        .unwrap();
        println!(
            "tutor: {}\nfollow_ups={:?}",
            answer.content, answer.follow_ups
        );
        assert!(!tutor_streamed.contains(follow_up::FOLLOW_UP_MARKER));
        assert!(!answer.follow_ups.is_empty(), "答疑应给出推荐追问");
        let _ = std::fs::remove_dir_all(root);
    }

    /// `REDLARK_E2E_MOONSHOT_KEY=<key> cargo test agent::tasks::tests::real_passage -- --ignored --nocapture`
    /// 真实调用：导入材料逐句翻译（REDLARK_E2E_MOONSHOT_KEY；REDLARK_AGENT_BIN 指向已编译的 sidecar）
    #[tokio::test]
    #[ignore]
    async fn real_passage_translate_with_kimi_k3() {
        let key = std::env::var("REDLARK_E2E_MOONSHOT_KEY").expect("需要 REDLARK_E2E_MOONSHOT_KEY");
        let model: AIModelConfig = serde_json::from_value(json!({
            "id": 1, "name": "kimi-k3", "displayName": "Kimi K3", "modelId": "kimi-k3",
            "description": null, "maxTokens": 32000, "temperature": 1.0,
            "isActive": true, "isDefault": true, "createdAt": "", "updatedAt": "",
            "provider": { "id": 2, "name": "moonshot", "displayName": "月之暗面", "baseUrl": "https://api.moonshot.cn/v1",
                "apiKey": key, "description": null, "piProvider": "moonshotai-cn", "api": "openai-completions",
                "isActive": true, "createdAt": "", "updatedAt": "" }
        }))
        .unwrap();
        let program = std::env::var_os("REDLARK_AGENT_BIN")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("target/debug/redlark-agent")
            });
        let root = std::env::temp_dir().join(format!("redlark-agent-e2e-{}", uuid::Uuid::new_v4()));
        let paths = AgentPaths {
            program,
            root: root.clone(),
        };
        let logger = crate::test_support::test_logger();
        let sentences: Vec<String> = [
            "The Lost Kite",
            "Mia had a bright red kite.",
            "One windy afternoon, the string slipped from her hand.",
            "The kite flew over the river and got stuck in an old oak tree.",
            "Her grandfather fetched a long ladder, and together they rescued it.",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let profile = PromptProfile::default();
        let t = translate_passage(
            &paths,
            &model,
            &profile,
            &TranslateSpec {
                title: None,
                sentences: &sentences,
                key_words: true,
                tags: &[],
            },
            &logger,
            || false,
        )
        .await
        .expect("翻译");
        let _ = std::fs::remove_dir_all(&root);
        println!(
            "title={} level={} key_words={:?}",
            t.title, t.level, t.key_words
        );
        for (en, zh) in sentences.iter().zip(&t.zh) {
            println!("{} => {}", en, zh);
        }
        assert_eq!(t.zh.len(), sentences.len());
        assert!(t.zh.iter().all(|z| !z.trim().is_empty()));
        assert!(!t.title.is_empty());
        assert!(["a1", "a2", "b1", "b2"].contains(&t.level.as_str()));
        assert!(!t.key_words.is_empty());
    }

    /// 真实调用：规划时从候选池挑目标词（新闻词汇本 + 无关场景，默认学习者档案）。
    /// 看挑出的词是否值得学、各篇是否都分到足够的词：
    /// `REDLARK_E2E_MOONSHOT_KEY=<key> cargo test agent::tasks::tests::real_passage_plan_picks -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn real_passage_plan_picks_worthwhile_words_with_kimi_k3() {
        let key = std::env::var("REDLARK_E2E_MOONSHOT_KEY").expect("需要 REDLARK_E2E_MOONSHOT_KEY");
        let model: AIModelConfig = serde_json::from_value(json!({
            "id": 1, "name": "kimi-k3", "displayName": "Kimi K3", "modelId": "kimi-k3",
            "description": null, "maxTokens": 32000, "temperature": 1.0,
            "isActive": true, "isDefault": true, "createdAt": "", "updatedAt": "",
            "provider": { "id": 2, "name": "moonshot", "displayName": "月之暗面", "baseUrl": "https://api.moonshot.cn/v1",
                "apiKey": key, "description": null, "piProvider": "moonshotai-cn", "api": "openai-completions",
                "isActive": true, "createdAt": "", "updatedAt": "" }
        }))
        .unwrap();
        let program = std::env::var_os("REDLARK_AGENT_BIN")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("target/debug/redlark-agent")
            });
        let root = std::env::temp_dir().join(format!("redlark-agent-e2e-{}", uuid::Uuid::new_v4()));
        let paths = AgentPaths {
            program,
            root: root.clone(),
        };
        let words = "accept, according, against, ahead, assertive, Beijing, binding, brands, briefed, called, cap, car, challenging, China, Chinese, citing, come, commerce, Commission, companies, curbs, days, diplomats, discussions, enter, eu, Europe, European, exports, Financial, get, goes, hopes, hybrid, imports, increasingly, industries, instead, its, lawmakers, majority, meanwhile, measure, ministry, more, negotiations, non, outlet, plan, policy, products, rejected, reported, request, resolute, resolution, response, restrictions, safeguard, said, sides, Times, top, towards, trade, unilateral, Union, voluntary, vowed, Wednesday";
        let pool: Vec<PassageTargetWord> = words
            .split(", ")
            .enumerate()
            .map(|(i, w)| PassageTargetWord {
                word_id: Some(i as i64 + 1),
                word: w.to_string(),
                required: false,
                meaning: None,
                forms: Vec::new(),
            })
            .collect();
        let scene = prompts::topic_scene("科学小组发布校园节水新办法的新闻稿");
        let prefs =
            crate::services::passage_rules::pick_preferences(Some("medium"), Some("common"));
        let started = Instant::now();
        let plan = plan_passages(
            &paths,
            &model,
            &PromptProfile::default(),
            &PlanSpec {
                scene: &scene,
                required: &[],
                pool: &pool,
                ai_pick: 10,
                pick_prefs: &prefs,
                length: "standard",
                ranges: [(60, 90), (90, 130), (130, 180)],
                feedback: "",
                free_words: 0,
            },
            &crate::test_support::test_logger(),
            || false,
        )
        .await
        .unwrap();
        println!("{:.1}s {}", started.elapsed().as_secs_f64(), plan.note);
        for item in &plan.items {
            println!(
                "· {}：{}",
                item.title,
                item.words
                    .iter()
                    .map(|w| w.word.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 真实调用：从已写好的短文里重新挑选目标词（原文出现、值得学、去掉基础词）：
    /// `REDLARK_E2E_MOONSHOT_KEY=<key> cargo test agent::tasks::tests::real_target_words -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn real_target_words_repick_with_kimi_k3() {
        let key = std::env::var("REDLARK_E2E_MOONSHOT_KEY").expect("需要 REDLARK_E2E_MOONSHOT_KEY");
        let model: AIModelConfig = serde_json::from_value(json!({
            "id": 1, "name": "kimi-k3", "displayName": "Kimi K3", "modelId": "kimi-k3",
            "description": null, "maxTokens": 32000, "temperature": 1.0,
            "isActive": true, "isDefault": true, "createdAt": "", "updatedAt": "",
            "provider": { "id": 2, "name": "moonshot", "displayName": "月之暗面", "baseUrl": "https://api.moonshot.cn/v1",
                "apiKey": key, "description": null, "piProvider": "moonshotai-cn", "api": "openai-completions",
                "isActive": true, "createdAt": "", "updatedAt": "" }
        }))
        .unwrap();
        let program = std::env::var_os("REDLARK_AGENT_BIN")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("target/debug/redlark-agent")
            });
        let root = std::env::temp_dir().join(format!("redlark-agent-e2e-{}", uuid::Uuid::new_v4()));
        let paths = AgentPaths {
            program,
            root: root.clone(),
        };
        let sentences = [
            "The science group has a new plan to save water at school.",
            "One day, they visit the water room.",
            "They find many taps are often left open.",
            "Water runs and runs, and nobody uses it.",
            "\"This is a big waste!\" says Meimei.",
            "The team puts small water-saving parts on every tap.",
            "Every day, they write down the numbers on the water meter.",
            "A few days later, the numbers are much lower.",
            "The school uses less water and saves more money.",
            "Everyone is happy and gives the plan a fun name: \"Tap Team\".",
        ];
        let full = sentences.join(" ");
        let text = sentences
            .iter()
            .enumerate()
            .map(|(i, s)| format!("{}. {}", i + 1, s))
            .collect::<Vec<_>>()
            .join("\n");
        let book_words: Vec<String> = vec!["plan".into(), "more".into()];
        let instruction = std::env::var("TARGET_WORDS_INSTRUCTION").unwrap_or_default();
        let message = passage_target_words_message(&TargetWordsSpec {
            title: "The Water Team's Big Idea",
            text: &text,
            count: 10,
            pick_prefs: &crate::services::passage_rules::pick_preferences(
                Some("medium"),
                Some("common"),
            ),
            book_words: &book_words,
            current: &book_words,
            instruction: &instruction,
        });
        let started = Instant::now();
        let words = suggest_target_words(
            &paths,
            &model,
            &PromptProfile::default(),
            &message,
            &full,
            &crate::test_support::test_logger(),
        )
        .await
        .unwrap();
        println!("{:.1}s", started.elapsed().as_secs_f64());
        for (w, m, forms) in &words {
            println!("· {w} {m} {forms:?}");
        }
        assert!(words.len() >= 5);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    #[ignore]
    async fn real_passage_generate_questions_and_grade_with_kimi_k3() {
        let key = std::env::var("REDLARK_E2E_MOONSHOT_KEY").expect("需要 REDLARK_E2E_MOONSHOT_KEY");
        let model: AIModelConfig = serde_json::from_value(json!({
            "id": 1, "name": "kimi-k3", "displayName": "Kimi K3", "modelId": "kimi-k3",
            "description": null, "maxTokens": 32000, "temperature": 1.0,
            "isActive": true, "isDefault": true, "createdAt": "", "updatedAt": "",
            "provider": { "id": 2, "name": "moonshot", "displayName": "月之暗面", "baseUrl": "https://api.moonshot.cn/v1",
                "apiKey": key, "description": null, "piProvider": "moonshotai-cn", "api": "openai-completions",
                "isActive": true, "createdAt": "", "updatedAt": "" }
        }))
        .unwrap();
        let program = std::env::var_os("REDLARK_AGENT_BIN")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("target/debug/redlark-agent")
            });
        let root = std::env::temp_dir().join(format!("redlark-agent-e2e-{}", uuid::Uuid::new_v4()));
        let paths = AgentPaths {
            program,
            root: root.clone(),
        };
        let logger = crate::test_support::test_logger();
        let word = |i: usize, w: &str| PassageTargetWord {
            word_id: Some(i as i64 + 1),
            word: w.to_string(),
            required: false,
            meaning: None,
            forms: Vec::new(),
        };
        let required: Vec<PassageTargetWord> = ["passport", "customs", "luggage"]
            .iter()
            .enumerate()
            .map(|(i, w)| word(i, w))
            .collect();
        let pool: Vec<PassageTargetWord> = [
            "gate", "ticket", "hotel", "map", "menu", "delay", "apple", "homework",
        ]
        .iter()
        .enumerate()
        .map(|(i, w)| word(i + 10, w))
        .collect();
        let scene = prompts::book_scene(
            "出国旅行",
            "出国旅行常用词：机场、海关、酒店、问路、点餐",
            &[],
        );
        let started = Instant::now();
        let passage = generate_passage(
            &paths,
            &model,
            &PromptProfile::default(),
            &PassageSpec {
                scene: &scene,
                outline: "",
                title: "",
                required: &required,
                pool: &pool,
                ai_pick: 3,
                pick_prefs: "挑词偏好：优先日常生活中常用的高频词。",
                min_words: 60,
                max_words: 100,
                tags: &[],
            },
            &logger,
            || false,
        )
        .await
        .unwrap();
        println!(
            "{:.1}s「{}」{} 词，目标词 {:?}",
            started.elapsed().as_secs_f64(),
            passage.title,
            passage.word_count,
            passage
                .target_words
                .iter()
                .map(|w| (&w.word, w.required))
                .collect::<Vec<_>>()
        );
        for s in &passage.sentences {
            println!("  {}  /  {}", s.en, s.zh);
        }
        assert!(passage.target_words.iter().filter(|w| w.required).count() == 3);

        let spec = QuestionSetSpec {
            cloze: 4,
            choice: 2,
            true_false: 2,
            open: 1,
            word_meaning: 0,
            word_context: 0,
            word_synonym: 0,
            word_match: 0,
            word_fill: 0,
            difficulty: "standard".into(),
        };
        let started = Instant::now();
        let set = generate_questions(
            &paths,
            &model,
            &PromptProfile::default(),
            &QuestionsSpec {
                mode: "reading",
                title: &passage.title,
                sentences: &passage.sentences,
                targets: &passage.target_words,
                spec: &spec,
            },
            &logger,
            || false,
        )
        .await
        .unwrap();
        println!("出题 {:.1}s：", started.elapsed().as_secs_f64());
        for q in &set.questions {
            println!("  [{}] {} {:?} → {:?}", q.kind, q.stem, q.options, q.answer);
        }
        assert!(set.questions.iter().filter(|q| q.kind == "cloze").count() >= 3);

        let open = set
            .questions
            .iter()
            .find(|q| q.kind == "open")
            .expect("应有开放题");
        let reference = open.reference_answer.as_deref().unwrap_or("");
        let answers = [
            OpenAnswer {
                question: &open.stem,
                reference_answer: reference,
                rubric: &open.rubric,
                answer: reference,
            },
            OpenAnswer {
                question: &open.stem,
                reference_answer: reference,
                rubric: &open.rubric,
                answer: "yes",
            },
        ];
        let text: String = passage
            .sentences
            .iter()
            .map(|s| s.en.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let grades = grade_open_answers(
            &paths,
            &model,
            &PromptProfile::default(),
            &text,
            &answers,
            &logger,
        )
        .await
        .unwrap();
        println!("评分：{:?}", grades);
        let (good, bad) = (grades[0].as_ref().unwrap().0, grades[1].as_ref().unwrap().0);
        assert!(good > bad, "参考答案应比 yes 得分高");
        let _ = std::fs::remove_dir_all(root);
    }

    /// `REDLARK_E2E_MOONSHOT_KEY=<key> cargo test agent::tasks::tests::real_phonics -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn real_phonics_batch_with_kimi_k3() {
        let key = std::env::var("REDLARK_E2E_MOONSHOT_KEY").expect("需要 REDLARK_E2E_MOONSHOT_KEY");
        let model: AIModelConfig = serde_json::from_value(json!({
            "id": 1, "name": "kimi-k3", "displayName": "Kimi K3", "modelId": "kimi-k3",
            "description": null, "maxTokens": 32000, "temperature": 1.0,
            "isActive": true, "isDefault": true, "createdAt": "", "updatedAt": "",
            "provider": { "id": 2, "name": "moonshot", "displayName": "月之暗面", "baseUrl": "https://api.moonshot.cn/v1",
                "apiKey": key, "description": null, "piProvider": "moonshotai-cn", "api": "openai-completions",
                "isActive": true, "createdAt": "", "updatedAt": "" }
        }))
        .unwrap();
        let program = std::env::var_os("REDLARK_AGENT_BIN")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("target/debug/redlark-agent")
            });
        let root = std::env::temp_dir().join(format!("redlark-agent-e2e-{}", uuid::Uuid::new_v4()));
        let paths = AgentPaths {
            program,
            root: root.clone(),
        };
        let logger = crate::test_support::test_logger();
        let words: Vec<String> = ["elephant", "kite", "Sunday", "night", "table"]
            .iter()
            .map(|w| w.to_string())
            .collect();
        let started = Instant::now();
        let outcome = analyze_phonics_batch(
            &paths,
            &model,
            &PromptProfile::default(),
            &PhonicsContext::default(),
            &words,
            &logger,
        )
        .await
        .unwrap();
        println!(
            "{:.1}s missing={:?}",
            started.elapsed().as_secs_f64(),
            outcome.missing
        );
        for w in &outcome.analyzed {
            println!(
                "{} {} {} | {} | {}",
                w.word, w.ipa, w.syllables, w.phonics_rule, w.chinese_translation
            );
            assert_eq!(
                w.syllables.replace('-', "").to_lowercase(),
                w.word.to_lowercase()
            );
        }
        assert_eq!(outcome.analyzed.len(), 5);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn phonics_submission_is_limited_to_requested_words() {
        let requested = vec!["Baking".to_string(), "car".to_string(), "kite".to_string()];
        let details = json!({ "words": [
            { "word": "baking", "chinese_translation": "烘烤", "pos_abbreviation": "v.", "pos_english": "Verb",
              "pos_chinese": "动词", "ipa": "/ˈbeɪkɪŋ/", "syllables": "ba-king",
              "phonics_rule": "VCE Pattern | 魔法e规则", "analysis_explanation": "魔法 e",
              "examples": [
                  { "sentence": " Mom is baking a cake. ", "translation": "妈妈在烤蛋糕。" },
                  { "sentence": "We like baking bread.", "translation": "" },
                  { "sentence": "Dad is baking cookies.", "translation": "爸爸在烤饼干。" }
              ] },
            { "word": "CAR", "chinese_translation": "汽车", "ipa": "/kɑːr/", "syllables": "car" },
            { "word": "car", "chinese_translation": "重复" },
            { "word": "dog", "chinese_translation": "狗" }
        ]});
        let outcome = phonics_from_submission(&details, &requested);
        let words: Vec<(&str, &str)> = outcome
            .analyzed
            .iter()
            .map(|w| (w.word.as_str(), w.chinese_translation.as_str()))
            .collect();
        assert_eq!(words, vec![("Baking", "烘烤"), ("car", "汽车")]);
        // 不在请求里的（dog）单独记下，重复提交的 car 不算
        let corrected: Vec<&str> = outcome.corrected.iter().map(|w| w.word.as_str()).collect();
        assert_eq!(corrected, vec!["dog"]);
        assert_eq!(outcome.analyzed[0].phonics_rule, "VCE Pattern | 魔法e规则");
        // 例句：去空白，缺翻译的丢弃，顺序保留
        let examples: Vec<&str> = outcome.analyzed[0]
            .examples
            .iter()
            .map(|e| e.sentence.as_str())
            .collect();
        assert_eq!(
            examples,
            vec!["Mom is baking a cake.", "Dad is baking cookies."]
        );
        assert!(outcome.analyzed[1].examples.is_empty());
        assert_eq!(outcome.missing, vec!["kite".to_string()]);
    }

    #[test]
    fn phonics_task_exposes_only_submit_tool() {
        let task = phonics_batch_task(&PromptProfile::default());
        assert_eq!(task.tools, &["submit_phonics"]);
        assert!(task.system_prompt.contains("submit_phonics"));
        assert!(task.system_prompt.contains("Irregular | 不规则拼读"));
        assert!(!task.system_prompt.contains("CSV"));
    }

    /// 真实调用（花费 token，默认不跑）：
    /// `REDLARK_E2E_MOONSHOT_KEY=<key> cargo test agent::tasks::tests::real_plan -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn real_plan_order_with_kimi_k3() {
        use crate::services::study_planning::{build_schedule, normalize_order, PlanParams};
        let key = std::env::var("REDLARK_E2E_MOONSHOT_KEY").expect("需要 REDLARK_E2E_MOONSHOT_KEY");
        let model: AIModelConfig = serde_json::from_value(json!({
            "id": 1, "name": "kimi-k3", "displayName": "Kimi K3", "modelId": "kimi-k3",
            "description": null, "maxTokens": 32000, "temperature": 1.0,
            "isActive": true, "isDefault": true, "createdAt": "", "updatedAt": "",
            "provider": { "id": 2, "name": "moonshot", "displayName": "月之暗面", "baseUrl": "https://api.moonshot.cn/v1",
                "apiKey": key, "description": null, "piProvider": "moonshotai-cn", "api": "openai-completions",
                "isActive": true, "createdAt": "", "updatedAt": "" }
        }))
        .unwrap();
        let program = std::env::var_os("REDLARK_AGENT_BIN")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("target/debug/redlark-agent")
            });
        let root = std::env::temp_dir().join(format!("redlark-agent-e2e-{}", uuid::Uuid::new_v4()));
        let paths = AgentPaths {
            program,
            root: root.clone(),
        };
        let logger = crate::test_support::test_logger();
        let raw = [
            ("elephant", "大象"),
            ("cat", "猫"),
            ("night", "夜晚"),
            ("cake", "蛋糕"),
            ("giraffe", "长颈鹿"),
            ("light", "光"),
            ("make", "做"),
            ("dog", "狗"),
            ("beautiful", "美丽的"),
            ("ship", "船"),
            ("right", "正确的"),
            ("lake", "湖"),
            ("fish", "鱼"),
            ("Tom", "汤姆"),
            ("sun", "太阳"),
            ("environment", "环境"),
            ("rain", "雨"),
            ("shop", "商店"),
            ("train", "火车"),
            ("red", "红色"),
        ];
        let words: Vec<PlanWord> = raw
            .iter()
            .enumerate()
            .map(|(i, (w, m))| PlanWord {
                word_id: 100 + i as i64,
                word: w.to_string(),
                wordbook_id: 1,
                meaning: Some(m.to_string()),
            })
            .collect();
        let started = Instant::now();
        let assessed = plan_word_order(
            &paths,
            &model,
            &PromptProfile::default(),
            &words,
            &logger,
            || false,
            |_| {},
        )
        .await
        .unwrap();
        let ordered = normalize_order(&words, &assessed);
        println!(
            "{:.1}s 模型给出 {} / {}",
            started.elapsed().as_secs_f64(),
            assessed.len(),
            words.len()
        );
        for (w, a) in &ordered {
            println!("{:<12} 难度{} {}", w.word, a.difficulty, a.priority);
        }
        let plan = build_schedule(
            &PlanParams {
                daily_new_words: 10,
                start_date: "2026-10-07".into(),
            },
            &ordered,
        )
        .unwrap();
        for d in &plan.daily_plans {
            let new: Vec<&str> = d
                .words
                .iter()
                .filter(|w| !w.is_review)
                .map(|w| w.word.as_str())
                .collect();
            println!(
                "第{}天 {} 新{:?} 复习{}",
                d.day,
                d.date,
                new,
                d.words.len() - new.len()
            );
        }
        assert_eq!(assessed.len(), words.len());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn learning_order_submission_keeps_model_order() {
        let details = json!({ "order": [
            { "id": 7, "difficulty": 1, "priority": "high" },
            { "id": "x", "difficulty": 2 },
            { "id": 3 }
        ]});
        let assessed = assessments_from_submission(&details);
        let summary: Vec<(i64, i32, &str)> = assessed
            .iter()
            .map(|a| (a.word_id, a.difficulty, a.priority.as_str()))
            .collect();
        assert_eq!(summary, vec![(7, 1, "high"), (3, 3, "medium")]);
        let task = plan_order_task(&PromptProfile::default());
        assert_eq!(task.tools, &["submit_learning_order"]);
        assert!(task.system_prompt.contains("小学生"));
    }
}

// ==================== 学习计划：起名字和说明（D78） ====================

pub fn plan_name_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "plan-name",
        system_prompt: prompts::system_prompt(PromptTask::PlanName, profile, &[]),
        tools: &[],
        // 一个名字一句话：不必多想
        default_thinking: "low",
    }
}

/// 从回复里取「名称：…」「说明：…」两行；名字不合格时为 None（说明可以没有）
pub fn plan_name_from_reply(text: &str) -> Option<(String, String)> {
    let field = |label: &str| {
        text.lines()
            .map(str::trim)
            .find_map(|l| {
                l.strip_prefix(label)
                    .or_else(|| l.strip_prefix(&label.replace('：', ":")))
            })
            .map(|v| {
                v.trim()
                    .trim_matches(['「', '」', '“', '”', '"', '《', '》'])
                    .trim()
                    .to_string()
            })
            .filter(|v| !v.is_empty())
    };
    let name = field("名称：")?;
    let count = name.chars().count();
    if !(2..=20).contains(&count) {
        return None;
    }
    let description: String = field("说明：")
        .unwrap_or_default()
        .chars()
        .take(80)
        .collect();
    Some((name, description))
}

/// 给计划起名字和写一句说明
pub async fn plan_name(
    paths: &AgentPaths,
    model: &AIModelConfig,
    profile: &PromptProfile,
    message: &str,
    logger: &Logger,
) -> AppResult<(String, String)> {
    let run = run_task(
        paths,
        &plan_name_task(profile),
        model,
        message,
        logger,
        |_| {},
    )
    .await?;
    plan_name_from_reply(&run.outcome.text).ok_or_else(|| {
        logger.warn(
            "PLAN_NAME",
            "计划名字不合格，没有采用",
            Some(&run.outcome.text.chars().take(200).collect::<String>()),
        );
        AppError::ExternalServiceError("没能起好名字，计划沿用原来的名字".to_string())
    })
}

#[cfg(test)]
mod plan_name_tests {
    use super::plan_name_from_reply;

    /// 今天的学习总结点评（D80）：没有单词时不出单词那段，做题与朗读照写，模板没有残留
    /// 片段讲解带上出自哪个视频（让 AI 知道是什么片子，不去猜）；没有视频名时整行不出现
    #[test]
    fn clip_guide_message_carries_the_source_video() {
        let lines = vec![("Run!".to_string(), "跑！".to_string())];
        let with =
            super::clip_guide_message("Funny Snack Nicknames", "F9 The Fast Saga", &lines, &[]);
        assert!(with.contains("出自视频：F9 The Fast Saga"));
        assert!(with.contains("1. Run!（跑！）"));
        let without = super::clip_guide_message("Funny Snack Nicknames", "", &lines, &[]);
        assert!(!without.contains("出自视频"));
        assert!(!without.contains("{{"));
    }

    #[test]
    fn day_tutor_message_lists_sets_and_reads() {
        let text = super::day_tutor_message(
            "环保词汇",
            "标准",
            "做题答对 5/16",
            &[],
            &[(
                "词汇理解《日常生活环保》：答对 5/16".to_string(),
                "1. plastic ✗".to_string(),
            )],
            &["朗读《A Gift》：读完了".to_string()],
            &[],
            "点评一下今天的练习",
        );
        assert!(text.contains("■ 词汇理解《日常生活环保》"));
        assert!(text.contains("朗读《A Gift》"));
        assert!(!text.contains("【单词拼读】"));
        assert!(!text.contains("{{"));
    }

    #[test]
    fn reads_name_and_description_lines() {
        assert_eq!(
            plan_name_from_reply("名称：「旅行英语一周突击」\n说明：把机场和酒店的常用词记牢"),
            Some((
                "旅行英语一周突击".to_string(),
                "把机场和酒店的常用词记牢".to_string()
            ))
        );
        assert_eq!(
            plan_name_from_reply("名称: 环保词汇").map(|r| r.1),
            Some(String::new())
        );
        assert_eq!(plan_name_from_reply("好的，这是名字"), None);
    }
}

// ==================== 首页：AI 老师的观察（D89） ====================

pub fn growth_note_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "growth-note",
        system_prompt: prompts::system_prompt(PromptTask::GrowthNote, profile, &[]),
        tools: &[],
        // 两三句话：不必多想
        default_thinking: "low",
    }
}

/// 计数用的单位（事实里实际出现的说法）：数字后面紧跟这些时连同单位一起核对，长的在前（「分钟」先于「分」）
const NOTE_UNITS: [&str; 15] = [
    "分钟", "小时", "个", "篇", "天", "周", "次", "级", "%", "％", "词", "句", "分", "套", "枚",
];

/// 一段话里的数字：(数字, 紧跟着的单位)。空白不算；单位只认 `NOTE_UNITS`，
/// 后面是别的字（「200啦」「186，」）时只有数字
fn numbers_in(text: &str) -> Vec<(String, Option<&'static str>)> {
    let chars: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let mut number = String::new();
        while i < chars.len()
            && (chars[i].is_ascii_digit()
                || (chars[i] == '.' && chars.get(i + 1).is_some_and(|c| c.is_ascii_digit())))
        {
            number.push(chars[i]);
            i += 1;
        }
        let rest: String = chars[i..].iter().take(2).collect();
        let unit = NOTE_UNITS.iter().copied().find(|u| rest.starts_with(u));
        out.push((number, unit));
    }
    out
}

/// 老师的话里事实没有的数字（连同单位）：带单位的要数字和单位都对得上，不带单位的只看数字有没有出现过
fn unknown_numbers(note: &str, facts: &str) -> Vec<String> {
    let known = numbers_in(facts);
    let mut out: Vec<String> = Vec::new();
    for (number, unit) in numbers_in(note) {
        let ok = match unit {
            Some(u) => known.iter().any(|(n, ku)| *n == number && *ku == Some(u)),
            None => known.iter().any(|(n, _)| *n == number),
        };
        let token = format!("{}{}", number, unit.unwrap_or(""));
        if !ok && !out.contains(&token) {
            out.push(token);
        }
    }
    out
}

/// 收下老师的话：去掉多余的引号与空白，长度合适，而且里面的数字都出自事实（不编数字）；不合格时说明哪里不对
fn check_growth_note(text: &str, facts: &str) -> Result<String, String> {
    let note = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("")
        .trim_matches(['「', '」', '“', '”', '"'])
        .trim()
        .to_string();
    let len = note.chars().count();
    if note.starts_with('#') {
        return Err("不要标题，直接写两三句话".to_string());
    }
    if !(15..=200).contains(&len) {
        return Err(format!("写了 {} 个字，要在 15 到 200 字之间", len));
    }
    let unknown = unknown_numbers(&note, facts);
    if !unknown.is_empty() {
        return Err(format!(
            "这些数字在事实里找不到：{}。数字只能用事实里写着的（连同单位）",
            unknown.join("、")
        ));
    }
    Ok(note)
}

/// 同 `check_growth_note`，不合格为 None
#[cfg(test)]
fn growth_note_from_reply(text: &str, facts: &str) -> Option<String> {
    check_growth_note(text, facts).ok()
}

/// 写首页上 AI 老师的观察。数字对不上（或长短不合适）时把问题交回去重写一次
pub async fn growth_note(
    paths: &AgentPaths,
    model: &AIModelConfig,
    profile: &PromptProfile,
    facts: &str,
    logger: &Logger,
) -> AppResult<String> {
    let task = growth_note_task(profile);
    let run = run_task(paths, &task, model, facts, logger, |_| {}).await?;
    let problem = match check_growth_note(&run.outcome.text, facts) {
        Ok(note) => return Ok(note),
        Err(problem) => problem,
    };
    logger.warn(
        "GROWTH_NOTE",
        &format!("老师的观察不合格（{}），交回去重写一次", problem),
        Some(&run.outcome.text.chars().take(300).collect::<String>()),
    );
    let retry = format!(
        "{}\n\n你上一次写的是：「{}」\n没有采用：{}。请按上面的事实重写。",
        facts,
        run.outcome.text.trim(),
        problem
    );
    let run = run_task(paths, &task, model, &retry, logger, |_| {}).await?;
    check_growth_note(&run.outcome.text, facts).map_err(|problem| {
        logger.warn(
            "GROWTH_NOTE",
            &format!("老师的观察重写后仍不合格（{}），没有采用", problem),
            Some(&run.outcome.text.chars().take(300).collect::<String>()),
        );
        AppError::ExternalServiceError("老师这次没写好，稍后再试".to_string())
    })
}

#[cfg(test)]
mod growth_note_tests {
    use super::{growth_note_from_reply, numbers_in, unknown_numbers};

    #[test]
    fn numbers_are_found() {
        assert_eq!(
            numbers_in("从 33 分到 100 分，还差 2.5 小时，学了 20 分钟。"),
            vec![
                ("33".to_string(), Some("分")),
                ("100".to_string(), Some("分")),
                ("2.5".to_string(), Some("小时")),
                ("20".to_string(), Some("分钟")),
            ]
        );
        // 后面是语气词、标点：不是单位
        assert_eq!(
            numbers_in("快到200啦！已经186，"),
            vec![("200".to_string(), None), ("186".to_string(), None)]
        );
    }

    /// 数字后面跟语气词、标点的正常说法不拒；说成事实里没有的单位才拒
    #[test]
    fn particles_and_punctuation_are_not_units() {
        let facts = "认识的英语单词：186 个；下一站 200 个，还差 14 个";
        assert!(
            growth_note_from_reply("你已经认识186个词了，离200啦就差一点点，加油哦！", facts)
                .is_some()
        );
        assert!(
            growth_note_from_reply("认识的词已经有186，再认识14个就到200了。", facts).is_some()
        );
        assert!(
            growth_note_from_reply("你已经认识 186 个词了（离 200 只差 14 个）！", facts).is_some()
        );
        assert_eq!(
            unknown_numbers("再读 14 篇吧，还有 7 天", facts),
            vec!["14篇", "7天"]
        );
    }

    /// 数字只能出自事实；引号、换行去掉；太短的不要
    #[test]
    fn note_only_uses_numbers_from_the_facts() {
        let facts = "认识的英语单词：186 个；下一站 200 个，还差 14 个";
        assert_eq!(
            growth_note_from_reply(
                "「你已经认识 186 个词了！\n再认识 14 个就到 200 个，加油。」",
                facts
            )
            .as_deref(),
            Some("你已经认识 186 个词了！再认识 14 个就到 200 个，加油。")
        );
        assert!(
            growth_note_from_reply("你已经认识 190 个词了，再加把劲就到下一站啦。", facts)
                .is_none()
        );
        assert!(growth_note_from_reply("真棒！", facts).is_none());
        // 数字对、单位不对（编出来的「14 篇」）也不要
        assert!(
            growth_note_from_reply("你已经认识 186 个词了，再读 14 篇短文吧。", facts).is_none()
        );
    }

    /// 点评一次单词拼读的消息：有没有成绩、之前的对话都不留 `{{`
    #[test]
    fn session_tutor_message_renders_without_placeholders() {
        let history = [crate::types::wordbook::ChatTurn {
            role: "student".into(),
            content: "为什么错了".into(),
        }];
        for (summary, history) in [("通过 1/2", &history[..]), ("", &[][..])] {
            let m = crate::agent::tasks::session_tutor_message(
                "计划",
                "标准",
                summary,
                &[],
                history,
                "点评一下",
            );
            assert!(!m.contains("{{"), "{m}");
            assert!(m.starts_with("【这次单词拼读】"), "{m}");
            assert_eq!(m.contains("这次的成绩"), !summary.is_empty(), "{m}");
            assert_eq!(m.contains("之前的对话"), !history.is_empty(), "{m}");
        }
    }
}
