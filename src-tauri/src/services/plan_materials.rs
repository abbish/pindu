//! 从素材建学习计划（D69）：词汇本、短文、场景片段都是素材，都有自己的词。
//! - 单词拼读的词来自所选素材：词汇本的词 + 短文 / 片段的词汇（同一个词只取一次，先词汇本后短文，按选择顺序）；
//! - 短文的词汇已在某个词汇本里的直接用那个词（记忆进度跟着它）；不在任何词汇本的（单词卡）收进
//!   「素材里的词」这个不在词汇本列表里显示的内部词表，资料从单词卡复制，单词卡还没生成的之后补上；
//! - 日程按素材顺序排好、计划马上能用（从易到难由计划建好后的后台任务重排，与以前一致）。

use crate::error::{AppError, AppResult};
use crate::logger::Logger;
use crate::repositories::passage_repository::PassageRepository;
use crate::repositories::word_card_repository::WordCardRepository;
use crate::repositories::word_repository::WordRepository;
use crate::services::study_planning::{
    build_period_schedule, build_schedule, build_sprint_schedule, normalize_order, PlanParams,
    PlanWord, DAILY_NEW_WORDS_RANGE,
};
use crate::types::passage::PlanPassageInput;
use crate::types::study::{CreateStudyPlanWithScheduleRequest, StudyPlanAIResult};
use crate::types::Id;
use serde::{Deserialize, Serialize};
use sqlx::{SqliteConnection, SqlitePool};
use std::collections::HashSet;
use std::sync::Arc;

use crate::repositories::material_word_repository as material_words;
/// 内部词表：素材里不在任何词汇本的词收在这里（status hidden，不在词汇本列表里显示）
pub use crate::repositories::material_word_repository::material_book_conn;

/// 单词拼读的词从哪些素材来（顺序即学习顺序）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanWordSources {
    #[serde(default)]
    pub book_ids: Vec<Id>,
    /// 短文与场景片段
    #[serde(default)]
    pub passage_ids: Vec<Id>,
}

/// 往已有计划里加单词拼读的词（命令 add_plan_word_sources，D77）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddPlanWordSourcesRequest {
    pub plan_id: Id,
    pub sources: PlanWordSources,
}

impl PlanWordSources {
    pub fn is_empty(&self) -> bool {
        self.book_ids.is_empty() && self.passage_ids.is_empty()
    }
}

/// 预览（不用 AI）：所选素材的词按顺序排出的日程
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanMaterialsPreviewRequest {
    pub sources: PlanWordSources,
    pub daily_new_words: i32,
    /// 突击练法（D70）：几天学完；有值时按突击排（每天词数由总数推出，没有巩固期）
    #[serde(default)]
    pub sprint_days: Option<i64>,
    /// 几天学完新内容（D72）：有值时每天新词数由它算出（标准 / 长期记忆最多 50 个）
    #[serde(default)]
    pub plan_days: Option<i64>,
    /// 练习方法：sprint 时按突击排
    #[serde(default)]
    pub practice_mode: Option<String>,
    /// 从哪天开始（YYYY-MM-DD，默认今天；不能早于今天）
    #[serde(default)]
    pub start_date: Option<String>,
}

/// 从素材新建计划
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatePlanFromMaterialsRequest {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// 单词拼读的词从哪些素材来；为空 = 不练单词拼读
    #[serde(default)]
    pub word_sources: PlanWordSources,
    #[serde(default)]
    pub daily_new_words: i32,
    /// 短文练习任务（顺序即排期顺序）
    #[serde(default)]
    pub passages: Vec<PlanPassageInput>,
    #[serde(default)]
    pub passage_interval_days: Option<i64>,
    /// 练法（D70）：sprint 突击 / standard 标准（默认）/ thorough 扎实
    #[serde(default)]
    pub practice_mode: Option<String>,
    /// 突击练法：几天学完（1–7，默认 1）
    #[serde(default)]
    pub sprint_days: Option<i64>,
    /// 几天学完新内容（D72）：有值时每天新词数、做题与朗读的排法都由它算出（突击同 sprint_days）
    #[serde(default)]
    pub plan_days: Option<i64>,
    /// 从哪天开始（YYYY-MM-DD，默认今天；不能早于今天，最多一年后）；标准练法的日期范围 = 开始日 + 计划天数
    #[serde(default)]
    pub start_date: Option<String>,
}

/// 计划从哪天开始：默认今天；不能早于今天、不能晚于一年后
pub fn start_date_of(start: Option<&str>) -> AppResult<String> {
    let today = crate::time::local_today();
    let Some(text) = start.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(crate::time::format_date(today));
    };
    let date = crate::time::parse_date(text)
        .ok_or_else(|| AppError::ValidationError("开始日期格式不正确".to_string()))?;
    if date < today {
        return Err(AppError::ValidationError(
            "开始日期不能早于今天".to_string(),
        ));
    }
    if date > today + chrono::Duration::days(365) {
        return Err(AppError::ValidationError(
            "开始日期最多选一年以后".to_string(),
        ));
    }
    Ok(crate::time::format_date(date))
}

/// 素材里的一个词：已在词汇本里的有编号；单词卡的词还没有
#[derive(Debug, Clone, PartialEq)]
pub struct MaterialWord {
    pub word_id: Option<Id>,
    pub word: String,
    pub meaning: Option<String>,
    pub wordbook_id: Id,
}

/// 新建结果：计划编号，以及还缺单词卡、需要后台补的短文
#[derive(Debug, Clone)]
pub struct CreatedPlan {
    pub plan_id: Id,
    pub passages_missing_cards: Vec<Id>,
}

/// 按小写去重，保留第一次出现的
pub fn dedup_words(words: Vec<MaterialWord>) -> Vec<MaterialWord> {
    let mut seen = HashSet::new();
    words
        .into_iter()
        .filter(|w| {
            let key = w.word.trim().to_lowercase();
            !key.is_empty() && seen.insert(key)
        })
        .collect()
}

pub struct PlanMaterialService {
    pool: Arc<SqlitePool>,
    logger: Arc<Logger>,
}

impl PlanMaterialService {
    pub fn new(pool: Arc<SqlitePool>, logger: Arc<Logger>) -> Self {
        Self { pool, logger }
    }

    /// 所选素材里的词（去重，按素材顺序：先词汇本后短文）
    pub async fn words(&self, sources: &PlanWordSources) -> AppResult<Vec<MaterialWord>> {
        let mut out = Vec::new();
        let words = WordRepository::new(self.pool.clone(), self.logger.clone());
        for book_id in &sources.book_ids {
            for (id, word, book, meaning) in words.find_words_by_wordbook_ids(&[*book_id]).await? {
                out.push(MaterialWord {
                    word_id: Some(id),
                    word,
                    meaning,
                    wordbook_id: book,
                });
            }
        }
        let passages = PassageRepository::new(self.pool.clone());
        for passage_id in &sources.passage_ids {
            let Some(passage) = passages.find(*passage_id).await? else {
                continue;
            };
            let ids: Vec<Id> = passage
                .target_words
                .iter()
                .filter_map(|t| t.word_id)
                .collect();
            let existing = existing_word_books(&self.pool, &ids).await?;
            for t in &passage.target_words {
                // 词汇本里的词被删了：当成没收录的词，按单词卡收进内部词表
                let in_book = t.word_id.and_then(|id| existing.get(&id).map(|b| (id, *b)));
                out.push(MaterialWord {
                    word_id: in_book.map(|(id, _)| id),
                    word: t.word.trim().to_string(),
                    meaning: t.meaning.clone().filter(|m| !m.trim().is_empty()),
                    wordbook_id: in_book.map(|(_, b)| b).unwrap_or(0),
                });
            }
        }
        Ok(dedup_words(out))
    }

    /// 往已有计划里加单词拼读的词（D77，计划设置与新建页同一套素材）：词汇本的词、短文 / 片段的词汇，
    /// 不在词汇本的收进内部词表；计划里已有的词（同一个词）跳过。返回重排结果与还缺单词卡、要后台补的短文
    pub async fn add_sources(
        &self,
        plan_id: Id,
        sources: &PlanWordSources,
    ) -> AppResult<(crate::services::plan_pace::PlanPaceResult, Vec<Id>)> {
        let words = self.words(sources).await?;
        if words.is_empty() {
            return Err(AppError::ValidationError("所选素材里还没有词".to_string()));
        }
        let unrecorded: Vec<String> = words
            .iter()
            .filter(|w| w.word_id.is_none())
            .map(|w| w.word.clone())
            .collect();
        let cards = if unrecorded.is_empty() {
            Default::default()
        } else {
            WordCardRepository::new(self.pool.clone())
                .find_many(&unrecorded)
                .await?
        };
        let today = crate::time::local_today();
        let mut tx = crate::services::srs::begin_write(&self.pool).await?;
        let (ids, keys) =
            crate::repositories::plan_pace_repository::plan_word_keys_conn(&mut tx, plan_id)
                .await?;
        let fresh: Vec<MaterialWord> = words
            .into_iter()
            .filter(|w| {
                !w.word_id.is_some_and(|id| ids.contains(&id))
                    && !keys.contains(&w.word.trim().to_lowercase())
            })
            .collect();
        // 素材里的词都已经在计划里：不算错，什么都不改（added_words = 0）
        if fresh.is_empty() {
            return Ok((
                crate::services::plan_pace::PlanPaceResult {
                    remaining_new_words: 0,
                    learning_days: 0,
                    end_date: None,
                    added_words: 0,
                },
                Vec::new(),
            ));
        }
        let missing_cards = fresh.iter().any(|w| w.word_id.is_none());
        let plan_words = self.materialize_conn(&mut tx, &fresh, cards).await?;
        let result = crate::services::plan_pace::PlanPaceService::new(
            self.pool.clone(),
            self.logger.clone(),
        )
        .add_words_conn(
            &mut tx,
            plan_id,
            plan_words
                .into_iter()
                .map(|w| (w.word_id, w.word, w.wordbook_id))
                .collect(),
            today,
        )
        .await?;
        tx.commit().await?;
        Ok((
            result,
            if missing_cards {
                sources.passage_ids.clone()
            } else {
                Vec::new()
            },
        ))
    }

    /// 预览：按顺序排出的日程（还没收进词表的词用临时编号）
    pub async fn preview(
        &self,
        request: &PlanMaterialsPreviewRequest,
    ) -> AppResult<StudyPlanAIResult> {
        let sprint_days = match request.practice_mode.as_deref() {
            Some("sprint") => Some(request.plan_days.or(request.sprint_days).unwrap_or(1)),
            _ => request.sprint_days,
        };
        if sprint_days.is_none()
            && request.plan_days.is_none()
            && !DAILY_NEW_WORDS_RANGE.contains(&request.daily_new_words)
        {
            return Err(AppError::ValidationError(
                "每天新词数需在 1–50 之间".to_string(),
            ));
        }
        check_plan_days(
            request.practice_mode.as_deref().unwrap_or("standard"),
            true,
            request.plan_days,
        )?;
        let words = self.words(&request.sources).await?;
        if words.is_empty() {
            return Err(AppError::ValidationError("所选素材里还没有词".to_string()));
        }
        let plan_words: Vec<PlanWord> = words
            .iter()
            .enumerate()
            .map(|(i, w)| PlanWord {
                word_id: w.word_id.unwrap_or(-(i as i64) - 1),
                word: w.word.clone(),
                wordbook_id: w.wordbook_id,
                meaning: w.meaning.clone(),
            })
            .collect();
        let today = start_date_of(request.start_date.as_deref())?;
        let ordered = normalize_order(&plan_words, &[]);
        match (request.plan_days, sprint_days) {
            // 「练习方法 + 计划天数」（D72）
            (Some(days), _) => build_period_schedule(
                &today,
                &ordered,
                request.practice_mode.as_deref().unwrap_or("standard"),
                days,
            ),
            (None, Some(days)) => build_sprint_schedule(&today, &ordered, days),
            (None, None) => build_schedule(
                &PlanParams {
                    daily_new_words: request.daily_new_words,
                    start_date: today,
                },
                &ordered,
            ),
        }
    }

    /// 新建：收词 → 排日程 → 建计划与短文任务（一个事务）
    pub async fn create(&self, request: CreatePlanFromMaterialsRequest) -> AppResult<CreatedPlan> {
        let name = request.name.trim().to_string();
        if name.is_empty() {
            return Err(AppError::ValidationError(
                "学习计划名称不能为空".to_string(),
            ));
        }
        let with_words = !request.word_sources.is_empty();
        let mode = request
            .practice_mode
            .clone()
            .unwrap_or_else(|| "standard".to_string());
        if !crate::services::srs::PRACTICE_MODES.contains(&mode.as_str()) {
            return Err(AppError::ValidationError(
                "练习方法只能是标准、突击或长期记忆".to_string(),
            ));
        }
        let sprint = mode == "sprint";
        if with_words
            && !sprint
            && request.plan_days.is_none()
            && !DAILY_NEW_WORDS_RANGE.contains(&request.daily_new_words)
        {
            return Err(AppError::ValidationError(
                "每天新词数需在 1–50 之间".to_string(),
            ));
        }
        if !with_words && request.passages.is_empty() {
            return Err(AppError::ValidationError(
                "请先选好练什么和用哪些素材".to_string(),
            ));
        }
        check_plan_days(&mode, with_words, request.plan_days)?;
        let words = if with_words {
            self.words(&request.word_sources).await?
        } else {
            Vec::new()
        };
        if with_words && words.is_empty() {
            return Err(AppError::ValidationError(
                "所选素材里还没有词，单词拼读没有可学的词".to_string(),
            ));
        }
        // 从哪天开始（D78：用户选日期范围；默认今天）
        let today = start_date_of(request.start_date.as_deref())?;
        // 「几天学完」（D72）：做题与朗读均匀分到这些天里；没给时按间隔天数（每天一项）
        let (interval, per_day) = match request.plan_days {
            Some(days) => crate::services::plan_passages::spread(request.passages.len(), days),
            None => (
                request
                    .passage_interval_days
                    .unwrap_or(crate::services::plan_passages::DEFAULT_INTERVAL_DAYS),
                1,
            ),
        };

        // 单词卡在事务外先读好（事务占着写连接）
        let unrecorded: Vec<String> = words
            .iter()
            .filter(|w| w.word_id.is_none())
            .map(|w| w.word.clone())
            .collect();
        let cards = if unrecorded.is_empty() {
            Default::default()
        } else {
            WordCardRepository::new(self.pool.clone())
                .find_many(&unrecorded)
                .await?
        };
        let mut tx = crate::services::srs::begin_write(&self.pool).await?;
        let plan_words = if with_words {
            self.materialize_conn(&mut tx, &words, cards).await?
        } else {
            Vec::new()
        };
        let (content, ai_plan_data, end_date) = if with_words {
            let ordered = normalize_order(&plan_words, &[]);
            let schedule = match request.plan_days {
                // 「练习方法 + 计划天数」（D72）
                Some(days) => build_period_schedule(&today, &ordered, &mode, days)?,
                None if sprint => {
                    build_sprint_schedule(&today, &ordered, request.sprint_days.unwrap_or(1))?
                }
                None => build_schedule(
                    &PlanParams {
                        daily_new_words: request.daily_new_words,
                        start_date: today.clone(),
                    },
                    &ordered,
                )?,
            };
            let end = schedule.plan_metadata.end_date.clone();
            (
                if request.passages.is_empty() {
                    "words"
                } else {
                    "both"
                },
                serde_json::to_string(&schedule)
                    .map_err(|e| AppError::InternalError(format!("日程数据序列化失败：{e}")))?,
                end,
            )
        } else {
            // 每个排期日 per_day 项
            let slots = (request.passages.len() as i64 + per_day - 1) / per_day.max(1);
            let days = (slots - 1).max(0) * interval;
            let start = crate::time::parse_date(&today).unwrap_or_else(crate::time::local_today);
            // 用户选了日期范围（D78）：结束日就是选的那天（练习在范围里排开）
            let end = match request.plan_days {
                Some(d) => (start + chrono::Duration::days(d.max(1) - 1))
                    .max(start + chrono::Duration::days(days)),
                None => start + chrono::Duration::days(days),
            };
            ("passages", String::new(), crate::time::format_date(end))
        };
        let book_ids: Vec<Id> = plan_words
            .iter()
            .map(|w| w.wordbook_id)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        let chosen_end = end_date.clone();
        let plan_request = CreateStudyPlanWithScheduleRequest {
            name,
            description: request.description.trim().to_string(),
            intensity_level: String::new(),
            // 计划天数（D72 / D77）：设置页按它显示与修改
            study_period_days: request
                .plan_days
                .map(|d| d as i32)
                .or_else(|| {
                    let (s, e) = (
                        crate::time::parse_date(&today)?,
                        crate::time::parse_date(&end_date)?,
                    );
                    Some(((e - s).num_days() + 1) as i32)
                })
                .unwrap_or(0),
            review_frequency: 0,
            start_date: today,
            end_date,
            ai_plan_data,
            wordbook_ids: book_ids,
            status: Some("normal".to_string()),
            practice_content: Some(content.to_string()),
            passages: request.passages.clone(),
            passage_interval_days: Some(interval),
        };
        let plan_id = crate::services::study_plan::StudyPlanService::new(
            self.pool.clone(),
            self.logger.clone(),
        )
        .create_with_schedule_conn(&mut tx, plan_request)
        .await?;
        crate::repositories::plan_pace_repository::set_practice_mode_conn(&mut tx, plan_id, &mode)
            .await?;
        if per_day > 1 {
            crate::repositories::plan_passage_repository::PlanPassageRepository::set_per_day_conn(
                &mut tx, plan_id, per_day,
            )
            .await?;
            crate::services::plan_passages::reschedule_conn(
                &mut tx,
                plan_id,
                crate::time::local_today(),
            )
            .await?;
        }
        // 插入时练习方法还是列默认（长期记忆），排做题时按它多补了 11 天巩固：按真正的方法恢复结束日再重算（回归）
        crate::repositories::plan_pace_repository::restore_end_date_conn(
            &mut tx,
            plan_id,
            &chosen_end,
        )
        .await?;
        crate::repositories::plan_passage_repository::PlanPassageRepository::refresh_end_date_conn(
            &mut tx, plan_id,
        )
        .await?;
        tx.commit().await?;

        // 收进内部词表、但还没有单词卡的词：之后由后台任务补拼读资料（补好时同步过来）
        let missing_cards = words.iter().any(|w| w.word_id.is_none());
        Ok(CreatedPlan {
            plan_id,
            passages_missing_cards: if missing_cards {
                request.word_sources.passage_ids.clone()
            } else {
                Vec::new()
            },
        })
    }

    /// 没有编号的词收进内部词表（已有同一个词就用它），返回带编号的计划单词（顺序不变）
    async fn materialize_conn(
        &self,
        conn: &mut SqliteConnection,
        words: &[MaterialWord],
        mut cards: std::collections::HashMap<String, crate::types::material::WordCard>,
    ) -> AppResult<Vec<PlanWord>> {
        let mut book_id = None;
        let repository = WordRepository::new(self.pool.clone(), self.logger.clone());
        let mut out = Vec::with_capacity(words.len());
        for w in words {
            let (id, wordbook_id) = match w.word_id {
                Some(id) => (id, w.wordbook_id),
                None => {
                    let book = match book_id {
                        Some(b) => b,
                        None => {
                            let b = material_book_conn(conn).await?;
                            book_id = Some(b);
                            b
                        }
                    };
                    let key = w.word.trim().to_lowercase();
                    let existing = material_words::find_in_book_conn(conn, book, &key).await?;
                    let id = match existing {
                        Some(id) => id,
                        None => {
                            let mut word = match cards.remove(&key) {
                                Some(card) => {
                                    crate::services::word_cards::word_from_card(&card, Some(book))
                                }
                                None => crate::services::word_cards::word_from_card(
                                    &crate::types::material::WordCard {
                                        word: w.word.clone(),
                                        meaning: w.meaning.clone().unwrap_or_default(),
                                        kind: crate::types::wordbook::vocab_kind(&w.word)
                                            .to_string(),
                                        ..Default::default()
                                    },
                                    Some(book),
                                ),
                            };
                            if word.meaning.trim().is_empty() {
                                word.meaning = w.meaning.clone().unwrap_or_default();
                            }
                            repository.create_batch(conn, &[word]).await?[0]
                        }
                    };
                    (id, book)
                }
            };
            out.push(PlanWord {
                word_id: id,
                word: w.word.clone(),
                wordbook_id,
                meaning: w.meaning.clone(),
            });
        }
        Ok(out)
    }
}

/// 计划天数（D72 / D78）：长期记忆只能选固定的几档；只做题的计划与标准一样在 1–365 天之间（单词拼读的标准 / 突击由排程校验）
fn check_plan_days(mode: &str, with_words: bool, plan_days: Option<i64>) -> AppResult<()> {
    let Some(days) = plan_days else {
        return Ok(());
    };
    if with_words
        && mode == "thorough"
        && !crate::services::study_planning::THOROUGH_DAYS.contains(&days)
    {
        return Err(AppError::ValidationError(
            "长期记忆的周期只能选 3 周、1 个月、2 个月或 3 个月".to_string(),
        ));
    }
    if !with_words && !crate::services::study_planning::STANDARD_DAYS_RANGE.contains(&days) {
        return Err(AppError::ValidationError(
            "计划天数需在 1–365 天之间".to_string(),
        ));
    }
    Ok(())
}

/// 单词卡生成 / 更新后，同步到内部词表里的同一个词（它们照着单词卡来，D69）
pub async fn sync_from_card(
    pool: &SqlitePool,
    card: &crate::types::material::WordCard,
) -> AppResult<()> {
    let ids = material_words::hidden_ids_by_key(pool, &card.word.trim().to_lowercase()).await?;
    if ids.is_empty() {
        return Ok(());
    }
    let mut tx = pool.begin().await?;
    for id in &ids {
        material_words::apply_card_conn(&mut tx, *id, card).await?;
        if !card.examples.is_empty() {
            crate::repositories::word_repository::replace_examples_conn(
                &mut tx,
                *id,
                &card.examples,
            )
            .await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

/// 只有释义的单词卡（还没分析）：内部词表里同一个词释义空的补上，其余不动
pub async fn fill_meaning_from_card(pool: &SqlitePool, word: &str, meaning: &str) -> AppResult<()> {
    if meaning.trim().is_empty() {
        return Ok(());
    }
    let ids = material_words::hidden_ids_by_key(pool, &word.trim().to_lowercase()).await?;
    if ids.is_empty() {
        return Ok(());
    }
    let mut tx = pool.begin().await?;
    for id in &ids {
        material_words::fill_meaning_conn(&mut tx, *id, meaning).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// 这些单词还在（所在词汇本没删）的：单词编号 → 词汇本编号
async fn existing_word_books(
    pool: &SqlitePool,
    ids: &[Id],
) -> AppResult<std::collections::HashMap<Id, Id>> {
    Ok(material_words::existing_word_books(pool, ids)
        .await?
        .into_iter()
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(word: &str, id: Option<Id>) -> MaterialWord {
        MaterialWord {
            word_id: id,
            word: word.into(),
            meaning: None,
            wordbook_id: 0,
        }
    }

    use crate::services::passage::tests::seed_passage;
    use crate::test_support::{memory_pool, test_logger};
    use crate::types::material::WordCard;

    async fn plan_words(pool: &Arc<SqlitePool>, plan_id: Id) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT w.word FROM study_plan_words spw JOIN words w ON w.id = spw.word_id
             WHERE spw.plan_id = ? ORDER BY w.word",
        )
        .bind(plan_id)
        .fetch_all(pool.as_ref())
        .await
        .unwrap()
    }

    /// 从素材建计划：词汇本的词 + 短文的词汇（在词汇本里的直接用，不在的收进内部词表、资料来自单词卡）；
    /// 同一个词只取一次；内部词表不在词汇本列表里；第二个计划复用内部词表里的词；单词卡更新后同步过来
    #[tokio::test]
    async fn plan_from_materials_takes_words_from_books_and_passages() {
        let pool = memory_pool().await;
        let logger = test_logger();
        let (p1, set1) = seed_passage(&pool).await; // 词汇：passport、customs（在词汇本 970）、fly（不在）
        WordCardRepository::new(pool.clone())
            .upsert(&WordCard {
                word: "fly".into(),
                meaning: "飞".into(),
                ipa: "/flaɪ/".into(),
                ..Default::default()
            })
            .await
            .unwrap();
        let service = PlanMaterialService::new(pool.clone(), logger.clone());
        let sources = PlanWordSources {
            book_ids: vec![971],
            passage_ids: vec![p1],
        };
        let preview = service
            .preview(&PlanMaterialsPreviewRequest {
                sources: sources.clone(),
                daily_new_words: 5,
                sprint_days: None,
                plan_days: None,
                practice_mode: None,
                start_date: None,
            })
            .await
            .unwrap();
        assert_eq!(preview.plan_metadata.total_words, 5);

        let created = service
            .create(CreatePlanFromMaterialsRequest {
                name: "旅行".into(),
                description: String::new(),
                word_sources: sources.clone(),
                daily_new_words: 5,
                passages: vec![PlanPassageInput {
                    passage_id: p1,
                    set_id: Some(set1),
                    mode: "reading".into(),
                    pending: false,
                }],
                passage_interval_days: Some(2),
                practice_mode: None,
                sprint_days: None,
                plan_days: None,
                start_date: None,
            })
            .await
            .unwrap();
        assert_eq!(created.passages_missing_cards, vec![p1]);
        assert_eq!(
            plan_words(&pool, created.plan_id).await,
            ["customs", "fly", "key", "passport", "room"]
        );
        let (content, ipa): (String, Option<String>) = sqlx::query_as(
            "SELECT sp.practice_content, (SELECT w.ipa FROM words w JOIN word_books b ON b.id = w.word_book_id
                 WHERE b.status = 'hidden' AND w.word = 'fly') FROM study_plans sp WHERE sp.id = ?",
        )
        .bind(created.plan_id)
        .fetch_one(pool.as_ref())
        .await
        .unwrap();
        assert_eq!((content.as_str(), ipa.as_deref()), ("both", Some("/flaɪ/")));
        let books = crate::services::wordbook::WordBookService::new(pool.clone(), logger.clone())
            .get_word_books(false, None)
            .await
            .unwrap();
        assert!(books
            .iter()
            .all(|b| b.title != material_words::MATERIAL_BOOK_TITLE));

        // 只练单词拼读、只用短文：复用内部词表里的 fly
        let second = service
            .create(CreatePlanFromMaterialsRequest {
                name: "只练短文的词".into(),
                description: String::new(),
                word_sources: PlanWordSources {
                    book_ids: vec![],
                    passage_ids: vec![p1],
                },
                daily_new_words: 3,
                passages: vec![],
                passage_interval_days: None,
                practice_mode: None,
                sprint_days: None,
                plan_days: None,
                start_date: None,
            })
            .await
            .unwrap();
        assert_eq!(
            plan_words(&pool, second.plan_id).await,
            ["customs", "fly", "passport"]
        );
        let hidden_fly: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM words w JOIN word_books b ON b.id = w.word_book_id
             WHERE b.status = 'hidden' AND w.word = 'fly'",
        )
        .fetch_one(pool.as_ref())
        .await
        .unwrap();
        assert_eq!(hidden_fly, 1);

        // 单词卡更新：内部词表跟着更新
        sync_from_card(
            &pool,
            &WordCard {
                word: "Fly".into(),
                meaning: "飞；飞行".into(),
                syllables: "fly".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let (meaning, syllables, ipa): (String, Option<String>, Option<String>) = sqlx::query_as(
            "SELECT w.meaning, w.syllables, w.ipa FROM words w JOIN word_books b ON b.id = w.word_book_id
             WHERE b.status = 'hidden' AND w.word = 'fly'",
        )
        .fetch_one(pool.as_ref())
        .await
        .unwrap();
        assert_eq!(
            (meaning.as_str(), syllables.as_deref(), ipa.as_deref()),
            ("飞；飞行", Some("fly"), Some("/flaɪ/"))
        );

        // 没选练什么、素材里没有词：拒绝
        assert!(service
            .create(CreatePlanFromMaterialsRequest {
                name: "空".into(),
                description: String::new(),
                word_sources: PlanWordSources::default(),
                daily_new_words: 5,
                passages: vec![],
                passage_interval_days: None,
                practice_mode: None,
                sprint_days: None,
                plan_days: None,
                start_date: None,
            })
            .await
            .is_err());
        crate::time::assert_instants_canonical(&pool).await;
    }

    /// 突击练法（D70）：几天学完全部词、没有巩固期；每天词数不受 50 的上限
    /// 日期范围（D78）：从明天开始的 7 天，起止日照选的；开始日不能早于今天
    #[tokio::test]
    async fn plan_starts_on_the_chosen_date() {
        let pool = memory_pool().await;
        seed_passage(&pool).await; // 也建好词汇本 970 / 971
        let service = PlanMaterialService::new(pool.clone(), test_logger());
        let today = crate::time::local_today();
        let fmt = |d: chrono::NaiveDate| crate::time::format_date(d);
        let request = |start: chrono::NaiveDate| CreatePlanFromMaterialsRequest {
            name: "下周".into(),
            description: String::new(),
            word_sources: PlanWordSources {
                book_ids: vec![971],
                passage_ids: vec![],
            },
            daily_new_words: 0,
            passages: vec![],
            passage_interval_days: None,
            practice_mode: Some("standard".into()),
            sprint_days: None,
            plan_days: Some(7),
            start_date: Some(fmt(start)),
        };
        let created = service
            .create(request(today + chrono::Duration::days(1)))
            .await
            .unwrap();
        let (start, end): (String, String) =
            sqlx::query_as("SELECT start_date, end_date FROM study_plans WHERE id = ?")
                .bind(created.plan_id)
                .fetch_one(pool.as_ref())
                .await
                .unwrap();
        assert_eq!(
            (start, end),
            (
                fmt(today + chrono::Duration::days(1)),
                fmt(today + chrono::Duration::days(7))
            )
        );
        assert!(service
            .create(request(today - chrono::Duration::days(1)))
            .await
            .is_err());
    }

    /// 长期记忆（D72）：记下选的周期天数，结束日是周期最后一天——词少、几天就学完时也不提前（回归：曾记成 学新词天数 + 11）
    #[tokio::test]
    async fn thorough_plan_keeps_the_chosen_period() {
        let pool = memory_pool().await;
        seed_passage(&pool).await;
        let service = PlanMaterialService::new(pool.clone(), test_logger());
        let today = crate::time::local_today();
        let created = service
            .create(CreatePlanFromMaterialsRequest {
                name: "长期".into(),
                description: String::new(),
                word_sources: PlanWordSources {
                    book_ids: vec![971],
                    passage_ids: vec![],
                },
                daily_new_words: 0,
                passages: vec![],
                passage_interval_days: None,
                practice_mode: Some("thorough".into()),
                sprint_days: None,
                plan_days: Some(60),
                start_date: None,
            })
            .await
            .unwrap();
        let (days, end): (i64, String) =
            sqlx::query_as("SELECT study_period_days, end_date FROM study_plans WHERE id = ?")
                .bind(created.plan_id)
                .fetch_one(pool.as_ref())
                .await
                .unwrap();
        assert_eq!(
            (days, end),
            (
                60,
                crate::time::format_date(today + chrono::Duration::days(59))
            )
        );
    }

    /// 计划设置里加素材（D77）：短文的词汇收进计划（不在词汇本的进内部词表），已有的词跳过；全都有了就什么都不加
    #[tokio::test]
    async fn adding_material_words_to_an_existing_plan() {
        let pool = memory_pool().await;
        let (p1, _) = seed_passage(&pool).await; // 词汇：passport、customs、fly
        let service = PlanMaterialService::new(pool.clone(), test_logger());
        let created = service
            .create(CreatePlanFromMaterialsRequest {
                name: "先用词汇本".into(),
                description: String::new(),
                word_sources: PlanWordSources {
                    book_ids: vec![971],
                    passage_ids: vec![],
                },
                daily_new_words: 0,
                passages: vec![],
                passage_interval_days: None,
                practice_mode: Some("standard".into()),
                sprint_days: None,
                plan_days: Some(7),
                start_date: None,
            })
            .await
            .unwrap();
        assert_eq!(plan_words(&pool, created.plan_id).await, ["key", "room"]);
        let sources = PlanWordSources {
            book_ids: vec![971],
            passage_ids: vec![p1],
        };
        let (result, missing) = service
            .add_sources(created.plan_id, &sources)
            .await
            .unwrap();
        assert_eq!(result.added_words, 3);
        assert_eq!(missing, vec![p1]);
        assert_eq!(
            plan_words(&pool, created.plan_id).await,
            ["customs", "fly", "key", "passport", "room"]
        );
        let (again, _) = service
            .add_sources(created.plan_id, &sources)
            .await
            .unwrap();
        assert_eq!(again.added_words, 0);
    }

    #[tokio::test]
    async fn sprint_plan_puts_all_words_into_the_given_days() {
        let pool = memory_pool().await;
        let (p1, _) = seed_passage(&pool).await;
        let service = PlanMaterialService::new(pool.clone(), test_logger());
        let created = service
            .create(CreatePlanFromMaterialsRequest {
                name: "考前突击".into(),
                description: String::new(),
                word_sources: PlanWordSources {
                    book_ids: vec![970, 971],
                    passage_ids: vec![p1],
                },
                daily_new_words: 0,
                passages: vec![],
                passage_interval_days: None,
                practice_mode: Some("sprint".into()),
                sprint_days: Some(1),
                plan_days: None,
                start_date: None,
            })
            .await
            .unwrap();
        let today = crate::time::format_date(crate::time::local_today());
        let (mode, end, days): (String, String, i64) = sqlx::query_as(
            "SELECT practice_mode, end_date, (SELECT COUNT(*) FROM study_plan_schedules s WHERE s.plan_id = sp.id)
             FROM study_plans sp WHERE id = ?",
        )
        .bind(created.plan_id)
        .fetch_one(pool.as_ref())
        .await
        .unwrap();
        assert_eq!((mode.as_str(), end, days), ("sprint", today, 1));
        // 7 个词（词汇本 970 四个、971 两个、短文里不在词汇本的 fly）都排在这一天
        assert_eq!(plan_words(&pool, created.plan_id).await.len(), 7);
        let preview = service
            .preview(&PlanMaterialsPreviewRequest {
                sources: PlanWordSources {
                    book_ids: vec![970, 971],
                    passage_ids: vec![],
                },
                daily_new_words: 0,
                sprint_days: Some(2),
                plan_days: None,
                practice_mode: None,
                start_date: None,
            })
            .await
            .unwrap();
        assert_eq!(
            (
                preview.daily_plans.len(),
                preview.plan_metadata.study_period_days
            ),
            (2, 2)
        );
        // 练法写错：拒绝
        assert!(service
            .create(CreatePlanFromMaterialsRequest {
                name: "x".into(),
                description: String::new(),
                word_sources: PlanWordSources {
                    book_ids: vec![970],
                    passage_ids: vec![]
                },
                daily_new_words: 5,
                passages: vec![],
                passage_interval_days: None,
                practice_mode: Some("fast".into()),
                sprint_days: None,
                plan_days: None,
                start_date: None,
            })
            .await
            .is_err());
    }

    /// 「几天学完」（D72）：每天新词数由天数算出；做题与朗读均匀分到这些天里，项多时一天几项
    #[tokio::test]
    async fn plan_days_drive_words_per_day_and_task_spacing() {
        let pool = memory_pool().await;
        let (p1, set1) = seed_passage(&pool).await;
        let p2 = crate::services::passage::tests::seed_plain_passage(&pool, "Later").await;
        let service = PlanMaterialService::new(pool.clone(), test_logger());
        let task =
            |passage_id: Id, set_id: Option<Id>, mode: &str, pending: bool| PlanPassageInput {
                passage_id,
                set_id,
                mode: mode.into(),
                pending,
            };
        let created = service
            .create(CreatePlanFromMaterialsRequest {
                name: "两天".into(),
                description: String::new(),
                word_sources: PlanWordSources {
                    book_ids: vec![970, 971],
                    passage_ids: vec![],
                },
                daily_new_words: 0,
                passages: vec![
                    task(p1, Some(set1), "reading", false),
                    task(p1, None, "vocab", true),
                    task(p2, None, "reading", false),
                ],
                passage_interval_days: None,
                practice_mode: Some("standard".into()),
                sprint_days: None,
                plan_days: Some(2),
                start_date: None,
            })
            .await
            .unwrap();
        // 6 个词两天学完：每天 3 个
        let (daily, per_day): (i64, i64) =
            sqlx::query_as("SELECT daily_new_words, passage_per_day FROM study_plans WHERE id = ?")
                .bind(created.plan_id)
                .fetch_one(pool.as_ref())
                .await
                .unwrap();
        assert_eq!((daily, per_day), (3, 2));
        // 3 项练习两天：第一天两项、第二天一项
        let today = crate::time::local_today();
        let dates: Vec<String> = sqlx::query_scalar(
            "SELECT scheduled_date FROM study_plan_passages WHERE plan_id = ? ORDER BY sort_order",
        )
        .bind(created.plan_id)
        .fetch_all(pool.as_ref())
        .await
        .unwrap();
        let fmt = |d: chrono::NaiveDate| crate::time::format_date(d);
        assert_eq!(
            dates,
            vec![
                fmt(today),
                fmt(today),
                fmt(today + chrono::Duration::days(1))
            ]
        );
        // 标准 2 天带做题：结束日就是第 2 天，不按长期记忆多补 11 天（回归）
        let (end, period): (String, i64) =
            sqlx::query_as("SELECT end_date, study_period_days FROM study_plans WHERE id = ?")
                .bind(created.plan_id)
                .fetch_one(pool.as_ref())
                .await
                .unwrap();
        assert_eq!((end, period), (fmt(today + chrono::Duration::days(1)), 2));
    }

    #[test]
    fn dedup_keeps_first_occurrence_case_insensitively() {
        let out = dedup_words(vec![
            w("Apple", Some(1)),
            w("apple", None),
            w("pear", None),
            w("  ", None),
        ]);
        assert_eq!(
            out.iter()
                .map(|w| (w.word.as_str(), w.word_id))
                .collect::<Vec<_>>(),
            [("Apple", Some(1)), ("pear", None)]
        );
    }
}
