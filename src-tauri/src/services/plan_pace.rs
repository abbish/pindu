//! 计划就地调整（authoring-flows-redesign B5，用户决定：已开始的计划只做不丢数据的调整）：
//! - 改每天新词数：只重排“还没练过的日程”里的新词，保持原顺序；
//! - 追加词汇本：新词（未学，srs_box = 0）排在还没学的新词后面；
//! - 重排学习顺序：还没学的新词按 AI 给的从易到难顺序重新排（新建计划后在后台进行，plan-ux B5）。
//!
//! 已练过的日程、复习条目、`study_plan_words.srs_*` 与练习记录一律不动；全部在一个事务里。

use crate::error::{AppError, AppResult};
use crate::logger::Logger;
use crate::repositories::plan_pace_repository as repo;
use crate::repositories::plan_passage_repository::PlanPassageRepository;
use crate::repositories::study_plan_repository::StudyPlanRepository;
use crate::services::study_planning::{
    estimated_difficulty, standard_review_tail, PlanWord, WordAssessment, CONSOLIDATION_DAYS,
    SPRINT_DAYS_RANGE, STANDARD_DAYS_RANGE, THOROUGH_DAYS,
};
use crate::types::common::Id;
use chrono::{Duration, NaiveDate};
use serde::Serialize;
use sqlx::{SqliteConnection, SqlitePool};
use std::sync::Arc;

/// 调整后的结果（界面据此提示“剩余 N 个新词，X 天学完”）
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlanPaceResult {
    /// 还没学的新词数（含本次追加的）
    pub remaining_new_words: usize,
    /// 这些新词要学的天数
    pub learning_days: usize,
    /// 计划结束日期（最后一个新词日 + 巩固期）
    pub end_date: Option<String>,
    /// 本次追加的单词数（改节奏时为 0）
    pub added_words: usize,
}

/// 可以调整的状态：未结束的计划
const EDITABLE: [&str; 4] = ["Draft", "Pending", "Active", "Paused"];

/// 待放置的新词
struct PendingWord {
    word_id: Id,
    wordbook_id: Id,
    priority: String,
    difficulty_level: i32,
}

pub struct PlanPaceService {
    pool: Arc<SqlitePool>,
    plans: StudyPlanRepository,
}

impl PlanPaceService {
    pub fn new(pool: Arc<SqlitePool>, logger: Arc<Logger>) -> Self {
        Self {
            plans: StudyPlanRepository::new(pool.clone(), logger),
            pool,
        }
    }

    async fn ensure_editable(&self, conn: &mut SqliteConnection, plan_id: Id) -> AppResult<()> {
        let status = self
            .plans
            .find_unified_status_conn(conn, plan_id)
            .await?
            .ok_or_else(|| AppError::NotFound("学习计划不存在，可能已被删除".to_string()))?;
        if !EDITABLE.contains(&status.as_str()) {
            return Err(AppError::ValidationError(
                "计划已结束，不能再调整；可以“重新学习”后再改".to_string(),
            ));
        }
        Ok(())
    }

    /// 改每天新词数：只重排还没练过的新词日
    #[cfg(test)]
    pub async fn replan_pace(
        &self,
        plan_id: Id,
        daily_new_words: i32,
        today: NaiveDate,
    ) -> AppResult<PlanPaceResult> {
        if !crate::services::study_planning::DAILY_NEW_WORDS_RANGE.contains(&daily_new_words) {
            return Err(AppError::ValidationError(
                "每天新词数需在 1–50 之间".to_string(),
            ));
        }
        let mut tx = crate::services::srs::begin_write(&self.pool).await?;
        self.ensure_editable(&mut tx, plan_id).await?;
        let result = self
            .relayout(&mut tx, plan_id, daily_new_words, Vec::new(), None, today)
            .await?;
        tx.commit().await?;
        Ok(result)
    }

    /// 改计划天数（D77，设置页与 AI 老师）：标准 1–365 天（整个周期，最后约两成只复习，到结束日结束）；
    /// 长期记忆 21 / 30 / 60 / 90 天（最后 11 天按记忆曲线巩固）；突击 1–7 天。天数从开始日算；
    /// 还没学的新词平均分到剩下的学习日（从今天或开始日起），做题与朗读按剩下的天数重新分。练过的日程不动
    /// `mode`：同时换练习方法（标准 ↔ 长期记忆，天数按新方法检查；突击不能换，也不能换成突击）
    pub async fn set_period(
        &self,
        plan_id: Id,
        days: i64,
        mode: Option<&str>,
        today: NaiveDate,
    ) -> AppResult<PlanPaceResult> {
        let mut tx = crate::services::srs::begin_write(&self.pool).await?;
        self.ensure_editable(&mut tx, plan_id).await?;
        let current = crate::repositories::srs_repository::SrsRepository::practice_mode_conn(
            &mut tx, plan_id,
        )
        .await?;
        let mode = match mode {
            Some(m) if m != current => {
                if current == "sprint" || !matches!(m, "standard" | "thorough") {
                    return Err(AppError::ValidationError(
                        "只能在标准和长期记忆之间切换；突击计划可以新建一个标准或长期记忆的计划"
                            .to_string(),
                    ));
                }
                repo::set_practice_mode_conn(&mut tx, plan_id, m).await?;
                m.to_string()
            }
            _ => current,
        };
        let learning = match mode.as_str() {
            "standard" => {
                if !STANDARD_DAYS_RANGE.contains(&days) {
                    return Err(AppError::ValidationError(
                        "计划天数需在 1–365 天之间".to_string(),
                    ));
                }
                days - standard_review_tail(days)
            }
            "sprint" => {
                if !SPRINT_DAYS_RANGE.contains(&days) {
                    return Err(AppError::ValidationError(
                        "突击计划需在 1–7 天内学完".to_string(),
                    ));
                }
                days
            }
            _ => {
                if !THOROUGH_DAYS.contains(&days) {
                    return Err(AppError::ValidationError(
                        "长期记忆的周期只能选 3 周、1 个月、2 个月或 3 个月".to_string(),
                    ));
                }
                days - CONSOLIDATION_DAYS as i64
            }
        }
        .max(1);
        let settings = PlanPassageRepository::settings_conn(&mut tx, plan_id)
            .await?
            .ok_or_else(|| AppError::NotFound("学习计划不存在，可能已被删除".to_string()))?;
        let start = settings
            .start_date
            .as_deref()
            .and_then(crate::time::parse_date)
            .unwrap_or(today);
        let from = start.max(today);
        // 剩下的学习日与整个周期剩下的天数（至少 1 天）
        let learning_left = ((start + Duration::days(learning - 1)) - from).num_days() + 1;
        let days_left = ((start + Duration::days(days - 1)) - from).num_days() + 1;
        // 选的周期在今天之前就结束了：剩下的会全挤到今天，不如让学习者选长一点
        if days_left < 1 {
            return Err(AppError::ValidationError(
                "这个计划已经开始了一段时间，选的周期在今天之前就结束了，请选长一点的".to_string(),
            ));
        }
        let open = repo::open_new_words_conn(&mut tx, plan_id).await?.len() as i64;
        let daily = if open == 0 {
            repo::daily_new_words_conn(&mut tx, plan_id).await?
        } else {
            let per_day = (open + learning_left.max(1) - 1) / learning_left.max(1);
            per_day.clamp(1, if mode == "thorough" { 50 } else { 500 }) as i32
        };
        // 标准与长期记忆的周期是选定的：结束日 = 周期最后一天（新词排到更晚时 relayout 再延后）
        let end =
            (mode != "sprint").then(|| crate::time::format_date(start + Duration::days(days - 1)));
        repo::set_period_conn(&mut tx, plan_id, days, end.as_deref()).await?;
        // 做题与朗读：没完成的按剩下的天数重新分（一天一项隔开，或每天几项）
        let pending = PlanPassageRepository::items_conn(&mut tx, plan_id)
            .await?
            .iter()
            .filter(|i| i.completed_at.is_none())
            .count();
        if pending > 0 {
            let (interval, per_day) =
                crate::services::plan_passages::spread(pending, days_left.max(1));
            PlanPassageRepository::update_settings_conn(
                &mut tx,
                plan_id,
                &settings.practice_content,
                interval,
            )
            .await?;
            PlanPassageRepository::set_per_day_conn(&mut tx, plan_id, per_day).await?;
            crate::services::plan_passages::reschedule_conn(&mut tx, plan_id, today).await?;
        }
        let result = self
            .relayout(&mut tx, plan_id, daily, Vec::new(), None, today)
            .await?;
        tx.commit().await?;
        Ok(result)
    }

    /// 往计划里加词（单词编号, 单词, 词汇本编号；调用方保证不在计划里）：只练做题的计划变成两者都练；
    /// 新词排在还没学的后面——标准 / 突击在剩下的天里重新分，长期记忆按每天新词数往后排（D77）
    pub(crate) async fn add_words_conn(
        &self,
        tx: &mut SqliteConnection,
        plan_id: Id,
        words: Vec<(Id, String, Id)>,
        today: NaiveDate,
    ) -> AppResult<PlanPaceResult> {
        self.ensure_editable(tx, plan_id).await?;
        let mut added = Vec::with_capacity(words.len());
        for (word_id, word, wordbook_id) in words {
            repo::insert_plan_word_conn(tx, plan_id, word_id).await?;
            let difficulty = estimated_difficulty(&word);
            added.push(PendingWord {
                word_id,
                wordbook_id,
                priority: if difficulty <= 2 { "high" } else { "medium" }.to_string(),
                difficulty_level: difficulty,
            });
        }
        if let Some(settings) = PlanPassageRepository::settings_conn(tx, plan_id).await? {
            if settings.practice_content == "passages" {
                PlanPassageRepository::update_settings_conn(
                    tx,
                    plan_id,
                    "both",
                    settings.interval_days,
                )
                .await?;
            }
        }
        let daily = repo::daily_new_words_conn(tx, plan_id).await?;
        self.relayout(tx, plan_id, daily, added, None, today).await
    }

    /// 追加词汇本：新词排在还没学的新词后面（按当前每天新词数）
    pub async fn add_word_books(
        &self,
        plan_id: Id,
        book_ids: &[Id],
        today: NaiveDate,
    ) -> AppResult<PlanPaceResult> {
        if book_ids.is_empty() {
            return Err(AppError::ValidationError(
                "请至少选择一个词汇本".to_string(),
            ));
        }
        let mut tx = crate::services::srs::begin_write(&self.pool).await?;
        self.ensure_editable(&mut tx, plan_id).await?;
        let words = repo::words_not_in_plan_conn(&mut tx, plan_id, book_ids).await?;
        if words.is_empty() {
            return Err(AppError::ValidationError(
                "这些词汇本里的单词都已经在计划中了".to_string(),
            ));
        }
        let words = words
            .into_iter()
            .map(|(id, word, book, _)| (id, word, book))
            .collect();
        let result = self.add_words_conn(&mut tx, plan_id, words, today).await?;
        tx.commit().await?;
        Ok(result)
    }

    /// 把没排进日程的新词排回去（重新学习后：在单词列表里跳过、被拿出日程的词）；没有这样的词时什么都不动
    pub async fn reschedule_unscheduled_conn(
        &self,
        conn: &mut SqliteConnection,
        plan_id: Id,
        today: NaiveDate,
    ) -> AppResult<()> {
        let extra: Vec<PendingWord> = repo::unscheduled_words_conn(conn, plan_id)
            .await?
            .into_iter()
            .map(|(word_id, word, wordbook_id)| {
                let difficulty = estimated_difficulty(&word);
                PendingWord {
                    word_id,
                    wordbook_id,
                    priority: if difficulty <= 2 { "high" } else { "medium" }.to_string(),
                    difficulty_level: difficulty,
                }
            })
            .collect();
        if extra.is_empty() {
            return Ok(());
        }
        let daily = repo::daily_new_words_conn(conn, plan_id).await?;
        self.relayout(conn, plan_id, daily, extra, None, today)
            .await?;
        Ok(())
    }

    /// 熟词（D70，界面「我已掌握」/ 跳过）：标上 → 记忆等级 5（算掌握）、不再复习，从还没练过的日程里拿掉，其余新词重新铺开；
    /// 在练习里点的（带 session_id）：本次还没作答的步骤记为免做、算通过（D73）；
    /// 撤销 → 学过的回到 1 级明天复习，没学过的作为新词排在还没学的新词后面。已练过的日程不动
    pub async fn set_known(
        &self,
        plan_id: Id,
        word_ids: &[Id],
        known: bool,
        session_id: Option<&str>,
        today: NaiveDate,
    ) -> AppResult<PlanPaceResult> {
        if word_ids.is_empty() {
            return Err(AppError::ValidationError("请至少选一个词".to_string()));
        }
        let mut tx = crate::services::srs::begin_write(&self.pool).await?;
        self.ensure_editable(&mut tx, plan_id).await?;
        // 只认计划里的词（AI 老师传错编号时说清楚，而不是说「标好了」）
        let (in_plan, _) = repo::plan_word_keys_conn(&mut tx, plan_id).await?;
        let outside = word_ids.iter().filter(|id| !in_plan.contains(id)).count();
        if outside > 0 {
            return Err(AppError::ValidationError(format!(
                "有 {outside} 个词不在这个计划里"
            )));
        }
        let extra = if known {
            repo::mark_known_conn(&mut tx, plan_id, word_ids).await?;
            // 成长记录（D87）：跳过的词算学过（认识），不算学会（会写）
            crate::repositories::growth_repository::GrowthRepository::record_known_conn(
                &mut tx,
                word_ids,
                &crate::time::format_date(today),
            )
            .await?;
            if let Some(session_id) = session_id {
                repo::record_known_in_session_conn(
                    &mut tx,
                    plan_id,
                    session_id,
                    word_ids,
                    &crate::time::now_utc(),
                )
                .await?;
            }
            repo::delete_open_rows_for_words_conn(&mut tx, plan_id, word_ids).await?;
            // 在单词列表里标的：哪天的词全都掌握了，那天就算练完（练习里点的由那次练习完成时算）
            if session_id.is_none() {
                repo::finish_all_known_days_conn(&mut tx, plan_id).await?;
            }
            Vec::new()
        } else {
            let tomorrow = crate::time::format_date(today + Duration::days(1));
            repo::unmark_known_conn(&mut tx, plan_id, word_ids, &tomorrow)
                .await?
                .into_iter()
                .map(|(word_id, word, wordbook_id)| {
                    let difficulty = estimated_difficulty(&word);
                    PendingWord {
                        word_id,
                        wordbook_id,
                        priority: if difficulty <= 2 { "high" } else { "medium" }.to_string(),
                        difficulty_level: difficulty,
                    }
                })
                .collect()
        };
        let daily = repo::daily_new_words_conn(&mut tx, plan_id).await?;
        let result = self
            .relayout(&mut tx, plan_id, daily, extra, None, today)
            .await?;
        // 全部掌握了（含熟词）且短文都完成：计划自动完成
        crate::services::plan_passages::try_auto_complete_conn(&self.plans, &mut tx, plan_id)
            .await?;
        tx.commit().await?;
        Ok(result)
    }

    /// 还没学的新词（给学习顺序排序用）
    pub async fn open_words(&self, plan_id: Id) -> AppResult<Vec<PlanWord>> {
        let mut conn = self.pool.acquire().await?;
        Ok(repo::open_new_word_texts_conn(&mut conn, plan_id)
            .await?
            .into_iter()
            .map(|(word_id, word, wordbook_id, meaning)| PlanWord {
                word_id,
                word,
                wordbook_id,
                meaning,
            })
            .collect())
    }

    /// 按给定顺序（从易到难）重排还没学的新词，并记下每个词的难度与优先级；
    /// 不在 `order` 里的词（如排序期间新追加的）保持原来的先后排在后面。已练过的日程不动
    pub async fn reorder_open(
        &self,
        plan_id: Id,
        order: &[WordAssessment],
        today: NaiveDate,
    ) -> AppResult<PlanPaceResult> {
        let mut tx = crate::services::srs::begin_write(&self.pool).await?;
        self.ensure_editable(&mut tx, plan_id).await?;
        let daily = repo::daily_new_words_conn(&mut tx, plan_id).await?;
        let result = self
            .relayout(&mut tx, plan_id, daily, Vec::new(), Some(order), today)
            .await?;
        tx.commit().await?;
        Ok(result)
    }

    /// 取出还没练过的新词（保持顺序）+ `extra`，按 `daily` 重新排日程
    async fn relayout(
        &self,
        conn: &mut SqliteConnection,
        plan_id: Id,
        daily: i32,
        extra: Vec<PendingWord>,
        order: Option<&[WordAssessment]>,
        today: NaiveDate,
    ) -> AppResult<PlanPaceResult> {
        let added_words = extra.len();
        let open = repo::open_new_words_conn(conn, plan_id).await?;
        // 起点：练过的计划从今天起（落后的也一起重新铺开）；没练过的保持原来的第一天
        let practiced = self.plans.has_practice_conn(conn, plan_id).await?;
        let first_open = open
            .iter()
            .filter_map(|w| crate::time::parse_date(&w.schedule_date))
            .min();
        let start = match (practiced, first_open) {
            (false, Some(first)) => first,
            // 没练过、又没有还没学的词（只做题的计划加词、取消「我已掌握」）：从开始日排起，开始日在以后的不提前到今天
            (false, None) => PlanPassageRepository::settings_conn(conn, plan_id)
                .await?
                .and_then(|s| s.start_date.as_deref().and_then(crate::time::parse_date))
                .map_or(today, |d| d.max(today)),
            _ => today,
        };

        repo::delete_schedule_word_rows_conn(
            conn,
            &open.iter().map(|w| w.row_id).collect::<Vec<_>>(),
        )
        .await?;
        let mut pending: Vec<PendingWord> = open
            .into_iter()
            .map(|w| PendingWord {
                word_id: w.word_id,
                wordbook_id: w.wordbook_id,
                priority: w.priority,
                difficulty_level: w.difficulty_level,
            })
            .collect();
        if let Some(order) = order {
            let rank: std::collections::HashMap<Id, (usize, &WordAssessment)> = order
                .iter()
                .enumerate()
                .map(|(i, a)| (a.word_id, (i, a)))
                .collect();
            for w in &mut pending {
                if let Some((_, a)) = rank.get(&w.word_id) {
                    w.priority = a.priority.clone();
                    w.difficulty_level = a.difficulty;
                }
            }
            // 稳定排序：排过的按给定顺序在前，没排到的保持原顺序在后
            pending.sort_by_key(|w| rank.get(&w.word_id).map_or(usize::MAX, |(i, _)| *i));
        }
        pending.extend(extra);
        let remaining_new_words = pending.len();
        // 标准 / 突击（D77）：守住计划天数——还没学的新词平均分到剩下的学习日，而不是按原来的每天新词数往后排
        let daily = match period_daily(conn, plan_id, start, remaining_new_words).await? {
            Some(d) => d,
            None => daily,
        };

        repo::recount_and_prune_conn(conn, plan_id).await?;
        repo::clear_day_numbers_conn(conn, plan_id).await?;

        let mut date = start;
        let mut temp_day = -1_000_000_000i64;
        let mut learning_days = 0usize;
        for chunk in pending.chunks(daily.max(1) as usize) {
            // 找一个还没练过的日子（练过的日子不往里加新词）
            let schedule_id = loop {
                let key = crate::time::format_date(date);
                match repo::schedule_on_date_conn(conn, plan_id, &key).await? {
                    Some((id, true)) => break id,
                    Some((_, false)) => date += Duration::days(1),
                    None => {
                        temp_day -= 1;
                        break repo::create_schedule_conn(conn, plan_id, &key, temp_day).await?;
                    }
                }
            };
            for w in chunk {
                repo::insert_new_word_conn(
                    conn,
                    schedule_id,
                    w.word_id,
                    w.wordbook_id,
                    &w.priority,
                    w.difficulty_level,
                )
                .await?;
            }
            learning_days += 1;
            date += Duration::days(1);
        }

        repo::recount_and_prune_conn(conn, plan_id).await?;
        repo::renumber_days_conn(conn, plan_id).await?;
        // 突击计划（D70）不安排复习：结束日就是最后一个新词日
        let mode =
            crate::repositories::srs_repository::SrsRepository::practice_mode_conn(conn, plan_id)
                .await?;
        let consolidation = if mode == "thorough" {
            CONSOLIDATION_DAYS as i64
        } else {
            0
        };
        let mut end_date = repo::last_new_word_date_conn(conn, plan_id)
            .await?
            .and_then(|d| crate::time::parse_date(&d))
            .map(|d| crate::time::format_date(d + Duration::days(consolidation)));
        // 标准与长期记忆（D72）：结束日是用户选的周期，只在新词排到更晚时延后
        if mode != "sprint" {
            let chosen = if mode == "standard" {
                crate::repositories::srs_repository::SrsRepository::plan_end_date_conn(
                    conn, plan_id,
                )
                .await?
            } else {
                // 长期记忆按开始日 + 选定天数算（结束日可能被延后过，不能拿它当选定的）
                repo::period_conn(conn, plan_id)
                    .await?
                    .and_then(|(_, days, start)| {
                        let start = start.as_deref().and_then(crate::time::parse_date)?;
                        (days > 0)
                            .then(|| crate::time::format_date(start + Duration::days(days - 1)))
                    })
            };
            end_date = match (chosen, end_date) {
                (Some(c), Some(e)) => Some(c.max(e)),
                (c, e) => c.or(e),
            };
        }
        repo::save_pace_conn(conn, plan_id, daily, end_date.as_deref()).await?;
        // 计划里有短文时，结束日取单词结束日与最后一篇短文中较晚的
        PlanPassageRepository::refresh_end_date_conn(conn, plan_id).await?;

        Ok(PlanPaceResult {
            remaining_new_words,
            learning_days,
            end_date,
            added_words,
        })
    }
}

/// 标准 / 突击计划在剩下的学习日里每天学几个新词；没有记计划天数、长期记忆（周期可以延长）或学习日已过时为 None
async fn period_daily(
    conn: &mut SqliteConnection,
    plan_id: Id,
    from: NaiveDate,
    open: usize,
) -> AppResult<Option<i32>> {
    let Some((mode, days, start)) = repo::period_conn(conn, plan_id).await? else {
        return Ok(None);
    };
    let Some(start) = start.as_deref().and_then(crate::time::parse_date) else {
        return Ok(None);
    };
    let learning = match mode.as_str() {
        "standard" => days - standard_review_tail(days),
        "sprint" => days,
        _ => return Ok(None),
    }
    .max(1);
    let left = ((start + Duration::days(learning - 1)) - from).num_days() + 1;
    if days <= 0 || left < 1 || open == 0 {
        return Ok(None);
    }
    Ok(Some(((open as i64 + left - 1) / left).clamp(1, 500) as i32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{memory_pool, seed_schedule, seed_session, test_logger};

    async fn count(pool: &SqlitePool, sql: &str, id: Id) -> i64 {
        sqlx::query_scalar(sql)
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    /// 计划：第 1 天（10-06）6 个新词；再把其中后 4 个挪到 10-08、10-09 两天，组成 3 个日程
    async fn plan_with_three_days(pool: &Arc<SqlitePool>) -> crate::test_support::ScheduleFixture {
        let fx = seed_schedule(pool, 6).await;
        for (i, date) in [(2, "2026-10-08"), (4, "2026-10-09")] {
            let id = sqlx::query(
                "INSERT INTO study_plan_schedules (plan_id, day_number, schedule_date, created_at, updated_at)
                 VALUES (?, ?, ?, strftime('%Y-%m-%dT%H:%M:%fZ','now'), strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
            )
            .bind(fx.plan_id)
            .bind(i as i64)
            .bind(date)
            .execute(pool.as_ref())
            .await
            .unwrap()
            .last_insert_rowid();
            for sw in &fx.schedule_word_ids[i..i + 2] {
                sqlx::query("UPDATE study_plan_schedule_words SET schedule_id = ? WHERE id = ?")
                    .bind(id)
                    .bind(sw)
                    .execute(pool.as_ref())
                    .await
                    .unwrap();
            }
        }
        for w in &fx.word_ids {
            sqlx::query("INSERT INTO study_plan_words (plan_id, word_id) VALUES (?, ?)")
                .bind(fx.plan_id)
                .bind(w)
                .execute(pool.as_ref())
                .await
                .unwrap();
        }
        repo::recount_and_prune_conn(&mut pool.acquire().await.unwrap(), fx.plan_id)
            .await
            .unwrap();
        fx
    }

    /// 开练后一题没答就退出，再在单词列表里把那天的词都标成「我已掌握」：那天算练完，空的未完成练习去掉（审查回归）
    #[tokio::test]
    async fn marking_a_whole_started_day_known_finishes_it() {
        let pool = memory_pool().await;
        let fx = plan_with_three_days(&pool).await;
        seed_session(&pool, &fx, "open", false).await;
        let today = crate::time::parse_date("2026-10-06").unwrap();
        PlanPaceService::new(pool.clone(), test_logger())
            .set_known(fx.plan_id, &fx.word_ids[..2], true, None, today)
            .await
            .unwrap();
        let status: String =
            sqlx::query_scalar("SELECT status FROM study_plan_schedules WHERE id = ?")
                .bind(fx.schedule_id)
                .fetch_one(pool.as_ref())
                .await
                .unwrap();
        assert_eq!(status, "completed");
        assert_eq!(
            count(
                &pool,
                "SELECT COUNT(*) FROM practice_sessions WHERE plan_id = ?",
                fx.plan_id
            )
            .await,
            0
        );
    }

    /// 改计划天数（D77）：标准按整个周期重算每天新词数与结束日；长期记忆只认固定周期；可以同时换方法
    #[tokio::test]
    async fn changing_the_period_respreads_open_words() {
        let pool = memory_pool().await;
        let fx = plan_with_three_days(&pool).await;
        let today = crate::time::parse_date("2026-10-06").unwrap();
        sqlx::query("UPDATE study_plans SET practice_mode = 'standard', start_date = '2026-10-06', unified_status = 'Pending' WHERE id = ?")
            .bind(fx.plan_id)
            .execute(pool.as_ref())
            .await
            .unwrap();
        let service = PlanPaceService::new(pool.clone(), test_logger());
        // 标准 4 天：最后 1 天只复习，6 个新词分到 3 天，每天 2 个，到 10-09 结束
        let r = service
            .set_period(fx.plan_id, 4, None, today)
            .await
            .unwrap();
        assert_eq!((r.remaining_new_words, r.learning_days), (6, 3));
        let (days, end, daily): (i64, String, i64) = sqlx::query_as(
            "SELECT study_period_days, end_date, daily_new_words FROM study_plans WHERE id = ?",
        )
        .bind(fx.plan_id)
        .fetch_one(pool.as_ref())
        .await
        .unwrap();
        assert_eq!((days, end.as_str(), daily), (4, "2026-10-09", 2));
        // 长期记忆只认 21 / 30 / 60 / 90
        assert!(service
            .set_period(fx.plan_id, 14, Some("thorough"), today)
            .await
            .is_err());
        assert_eq!(
            crate::repositories::srs_repository::SrsRepository::practice_mode_conn(
                &mut pool.acquire().await.unwrap(),
                fx.plan_id
            )
            .await
            .unwrap(),
            "standard",
            "天数不对时不换方法"
        );
        // 换成长期记忆 21 天：前 10 天学新词（每天 1 个），之后 11 天巩固
        let r = service
            .set_period(fx.plan_id, 21, Some("thorough"), today)
            .await
            .unwrap();
        assert_eq!(r.learning_days, 6);
        assert!(service
            .set_period(fx.plan_id, 30, Some("sprint"), today)
            .await
            .is_err());
    }

    #[tokio::test]
    async fn replanning_keeps_practiced_days_and_relays_open_new_words_from_today() {
        let pool = memory_pool().await;
        let fx = plan_with_three_days(&pool).await;
        // 第 1 天（10-06）练过，且第一个词已有记忆等级
        seed_session(&pool, &fx, "s1", true).await;
        sqlx::query(
            "UPDATE study_plan_words SET srs_box = 2, srs_due = '2026-10-09' WHERE word_id = ?",
        )
        .bind(fx.word_ids[0])
        .execute(pool.as_ref())
        .await
        .unwrap();
        let service = PlanPaceService::new(pool.clone(), test_logger());
        let today = NaiveDate::from_ymd_opt(2026, 10, 7).unwrap();

        let result = service.replan_pace(fx.plan_id, 3, today).await.unwrap();
        // 还没练过的 4 个新词（10-08、10-09 两天）按每天 3 个从今天起重排：10-07 三个、10-08 一个
        assert_eq!(result.remaining_new_words, 4);
        assert_eq!(result.learning_days, 2);
        assert_eq!(result.end_date.as_deref(), Some("2026-10-19"));

        let days: Vec<(i64, String, i64)> = sqlx::query_as(
            "SELECT day_number, schedule_date, new_words_count FROM study_plan_schedules WHERE plan_id = ? ORDER BY schedule_date",
        )
        .bind(fx.plan_id)
        .fetch_all(pool.as_ref())
        .await
        .unwrap();
        assert_eq!(
            days,
            vec![
                (1, "2026-10-06".to_string(), 2),
                (2, "2026-10-07".to_string(), 3),
                (3, "2026-10-08".to_string(), 1),
            ]
        );
        // 原顺序保持：word3 排在第 2 天的第一个
        let first_open: Id = sqlx::query_scalar(
            "SELECT sw.word_id FROM study_plan_schedule_words sw JOIN study_plan_schedules s ON s.id = sw.schedule_id
             WHERE s.plan_id = ? AND s.schedule_date = '2026-10-07' ORDER BY sw.id LIMIT 1",
        )
        .bind(fx.plan_id)
        .fetch_one(pool.as_ref())
        .await
        .unwrap();
        assert_eq!(first_open, fx.word_ids[2]);
        // 记忆等级与练习会话不动
        assert_eq!(
            count(
                &pool,
                "SELECT srs_box FROM study_plan_words WHERE word_id = ?",
                fx.word_ids[0]
            )
            .await,
            2
        );
        assert_eq!(
            count(
                &pool,
                "SELECT COUNT(*) FROM practice_sessions WHERE plan_id = ?",
                fx.plan_id
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "SELECT daily_new_words FROM study_plans WHERE id = ?",
                fx.plan_id
            )
            .await,
            3
        );
        crate::time::assert_instants_canonical(&pool).await;
    }

    #[tokio::test]
    async fn reordering_follows_the_given_order_for_open_words_only() {
        let pool = memory_pool().await;
        let fx = plan_with_three_days(&pool).await;
        // 第 1 天（word1、word2）练过：不参与重排
        seed_session(&pool, &fx, "s1", true).await;
        let service = PlanPaceService::new(pool.clone(), test_logger());
        let today = NaiveDate::from_ymd_opt(2026, 10, 7).unwrap();
        service.replan_pace(fx.plan_id, 2, today).await.unwrap();

        let open: Vec<Id> = service
            .open_words(fx.plan_id)
            .await
            .unwrap()
            .iter()
            .map(|w| w.word_id)
            .collect();
        assert_eq!(open, fx.word_ids[2..].to_vec());

        // 给出的顺序：word6、word5、word3（word4 没排到，放最后）
        let order: Vec<WordAssessment> = [5, 4, 2]
            .iter()
            .map(|&i| WordAssessment {
                word_id: fx.word_ids[i],
                difficulty: 1,
                priority: "high".to_string(),
            })
            .collect();
        service
            .reorder_open(fx.plan_id, &order, today)
            .await
            .unwrap();
        let after: Vec<Id> = service
            .open_words(fx.plan_id)
            .await
            .unwrap()
            .iter()
            .map(|w| w.word_id)
            .collect();
        assert_eq!(
            after,
            vec![
                fx.word_ids[5],
                fx.word_ids[4],
                fx.word_ids[2],
                fx.word_ids[3]
            ]
        );
        let difficulty: i64 = sqlx::query_scalar(
            "SELECT difficulty_level FROM study_plan_schedule_words WHERE word_id = ? AND is_review = FALSE",
        )
        .bind(fx.word_ids[5])
        .fetch_one(pool.as_ref())
        .await
        .unwrap();
        assert_eq!(difficulty, 1);
        // 练过的第 1 天不动
        assert_eq!(
            count(
                &pool,
                "SELECT new_words_count FROM study_plan_schedules WHERE plan_id = ? AND schedule_date = '2026-10-06'",
                fx.plan_id
            )
            .await,
            2
        );
        crate::time::assert_instants_canonical(&pool).await;
    }

    #[tokio::test]
    async fn unstarted_plans_keep_their_first_day_and_validate_input() {
        let pool = memory_pool().await;
        let fx = plan_with_three_days(&pool).await;
        let service = PlanPaceService::new(pool.clone(), test_logger());
        let today = NaiveDate::from_ymd_opt(2026, 10, 7).unwrap();
        assert!(service.replan_pace(fx.plan_id, 0, today).await.is_err());

        let result = service.replan_pace(fx.plan_id, 6, today).await.unwrap();
        assert_eq!((result.remaining_new_words, result.learning_days), (6, 1));
        let dates: Vec<String> = sqlx::query_scalar(
            "SELECT schedule_date FROM study_plan_schedules WHERE plan_id = ? ORDER BY schedule_date",
        )
        .bind(fx.plan_id)
        .fetch_all(pool.as_ref())
        .await
        .unwrap();
        assert_eq!(
            dates,
            vec!["2026-10-06".to_string()],
            "没开始的计划从原来的第 1 天排"
        );

        sqlx::query("UPDATE study_plans SET unified_status = 'Completed' WHERE id = ?")
            .bind(fx.plan_id)
            .execute(pool.as_ref())
            .await
            .unwrap();
        assert!(matches!(
            service.replan_pace(fx.plan_id, 5, today).await,
            Err(AppError::ValidationError(_))
        ));
    }

    #[tokio::test]
    async fn adding_word_books_appends_unlearned_new_words_without_duplicates() {
        let pool = memory_pool().await;
        let fx = plan_with_three_days(&pool).await;
        seed_session(&pool, &fx, "s1", true).await;
        // 另一个词汇本：2 个新词 + 1 个与计划里重名的词（word1）
        let book: Id = sqlx::query(
            "INSERT INTO word_books (title, description, created_at, last_used, updated_at)
             VALUES ('追加', '', strftime('%Y-%m-%dT%H:%M:%fZ','now'), strftime('%Y-%m-%dT%H:%M:%fZ','now'), strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
        )
        .execute(pool.as_ref())
        .await
        .unwrap()
        .last_insert_rowid();
        for w in ["giraffe", "zebra", "WORD1"] {
            sqlx::query(
                "INSERT INTO words (word, meaning, word_book_id, created_at, updated_at)
                 VALUES (?, '含义', ?, strftime('%Y-%m-%dT%H:%M:%fZ','now'), strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
            )
            .bind(w)
            .bind(book)
            .execute(pool.as_ref())
            .await
            .unwrap();
        }
        let service = PlanPaceService::new(pool.clone(), test_logger());
        let today = NaiveDate::from_ymd_opt(2026, 10, 7).unwrap();

        let result = service
            .add_word_books(fx.plan_id, &[book], today)
            .await
            .unwrap();
        assert_eq!(result.added_words, 2);
        assert_eq!(result.remaining_new_words, 6); // 4 个还没学的 + 2 个追加的
        assert_eq!(
            count(
                &pool,
                "SELECT total_words FROM study_plans WHERE id = ?",
                fx.plan_id
            )
            .await,
            8
        );
        let srs_boxes: Vec<i64> = sqlx::query_scalar(
            "SELECT spw.srs_box FROM study_plan_words spw JOIN words w ON w.id = spw.word_id
             WHERE spw.plan_id = ? AND w.word_book_id = ?",
        )
        .bind(fx.plan_id)
        .bind(book)
        .fetch_all(pool.as_ref())
        .await
        .unwrap();
        assert_eq!(srs_boxes, vec![0, 0]);
        // 再加一次：都已在计划中
        assert!(service
            .add_word_books(fx.plan_id, &[book], today)
            .await
            .is_err());
        crate::time::assert_instants_canonical(&pool).await;
    }
}
