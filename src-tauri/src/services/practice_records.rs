//! 题组练习记录与统计（D86）：素材里的题组（短文、场景片段、词汇本的词汇理解）每次作答都能回看，
//! 并按素材 / 题组汇总。计划里做的与自由练习都算，记录上标出来源。
//!
//! 成绩口径与前端 `utils/practiceGrade.ts::attemptPercent` 相同：客观题答对的 + 开放题得分，占全部分数的比例；
//! 开放题还没评分时只算客观题；没有题时算 100。

use crate::error::{AppError, AppResult};
use crate::repositories::passage_repository::{kind_breakdown, scored_questions};
use crate::repositories::practice_record_repository::{
    CompletedAttemptRow, PracticeRecordRepository,
};
use crate::types::common::Id;
use crate::types::passage::{
    PracticeRecordPage, PracticeRecordQuery, PracticeSetStats, PracticeStats, PracticeStatsQuery,
    PracticeTrendPoint, PracticeWrongWord,
};
use sqlx::SqlitePool;
use std::collections::HashMap;
use std::sync::Arc;

/// 成绩变化最多显示几次
const TREND_LEN: usize = 20;
/// 常错的词最多几个
const WRONG_WORDS_LEN: usize = 10;

const KINDS: [&str; 3] = ["passage", "clip", "word_book"];
const MODES: [&str; 3] = ["reading", "listening", "vocab"];
const SOURCES: [&str; 2] = ["plan", "free"];
const STATUSES: [&str; 2] = ["completed", "in_progress"];

/// 一次作答的正确率 0–100
pub fn attempt_percent(
    objective_correct: i64,
    objective_total: i64,
    open_score: Option<i64>,
    open_total: Option<i64>,
) -> f64 {
    let (got, full) = match (open_score, open_total) {
        (Some(score), Some(total)) if total > 0 => (score, total),
        _ => (0, 0),
    };
    let total = objective_total + full;
    if total > 0 {
        (objective_correct + got) as f64 * 100.0 / total as f64
    } else {
        100.0
    }
}

fn row_percent(a: &CompletedAttemptRow) -> f64 {
    attempt_percent(
        a.objective_correct,
        a.objective_total,
        a.open_score,
        a.open_total,
    )
}

/// 空字符串当没给；给了不认识的值报错（不悄悄忽略筛选）
fn choice(value: &Option<String>, allowed: &[&str], what: &str) -> AppResult<Option<String>> {
    match value.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(v) if allowed.contains(&v) => Ok(Some(v.to_string())),
        Some(v) => Err(AppError::ValidationError(format!("不认识的{what}：{v}"))),
    }
}

/// 汇总完成的作答（纯函数，便于测试）：总次数、时长、平均 / 最好 / 最近、成绩变化、各题组
pub fn summarize(attempts: &[CompletedAttemptRow], sets: &[(Id, String, String)]) -> PracticeStats {
    let percents: Vec<f64> = attempts.iter().map(row_percent).collect();
    let mut stats = PracticeStats {
        attempts: attempts.len() as i64,
        total_time: attempts.iter().map(|a| a.active_time).sum(),
        average_percent: (!percents.is_empty())
            .then(|| percents.iter().sum::<f64>() / percents.len() as f64),
        best_percent: percents.iter().copied().reduce(f64::max),
        latest_percent: percents.last().copied(),
        trend: attempts
            .iter()
            .zip(&percents)
            .skip(attempts.len().saturating_sub(TREND_LEN))
            .map(|(a, &percent)| PracticeTrendPoint {
                attempt_id: a.attempt_id,
                completed_at: a.completed_at.clone(),
                percent,
            })
            .collect(),
        ..Default::default()
    };
    stats.sets = sets
        .iter()
        .map(|(set_id, name, mode)| {
            let of_set: Vec<(&CompletedAttemptRow, f64)> = attempts
                .iter()
                .zip(percents.iter().copied())
                .filter(|(a, _)| a.set_id == *set_id)
                .collect();
            PracticeSetStats {
                set_id: *set_id,
                set_name: name.clone(),
                mode: mode.clone(),
                attempts: of_set.len() as i64,
                best_percent: of_set.iter().map(|(_, p)| *p).reduce(f64::max),
                latest_percent: of_set.last().map(|(_, p)| *p),
                latest_at: of_set.last().map(|(a, _)| a.completed_at.clone()),
            }
        })
        .collect();
    stats
}

/// 词汇理解题里答错过的词：按错的次数多到少，同样多按词排
pub fn wrong_words(
    attempts: &[CompletedAttemptRow],
    words: &HashMap<Id, String>,
) -> Vec<PracticeWrongWord> {
    let mut by_word: HashMap<String, (i64, i64)> = HashMap::new();
    for a in attempts {
        for (question_id, got, full) in scored_questions(&a.answers) {
            let Some(word) = words.get(&question_id) else {
                continue;
            };
            let entry = by_word.entry(word.clone()).or_default();
            entry.1 += 1;
            if got < full {
                entry.0 += 1;
            }
        }
    }
    let mut out: Vec<PracticeWrongWord> = by_word
        .into_iter()
        .filter(|(_, (wrong, _))| *wrong > 0)
        .map(|(word, (wrong, total))| PracticeWrongWord { word, wrong, total })
        .collect();
    out.sort_by(|a, b| b.wrong.cmp(&a.wrong).then_with(|| a.word.cmp(&b.word)));
    out.truncate(WRONG_WORDS_LEN);
    out
}

pub struct PracticeRecordService {
    repository: PracticeRecordRepository,
}

impl PracticeRecordService {
    pub fn new(pool: Arc<SqlitePool>) -> Self {
        Self {
            repository: PracticeRecordRepository::new(pool),
        }
    }

    pub async fn records(&self, query: &PracticeRecordQuery) -> AppResult<PracticeRecordPage> {
        let q = PracticeRecordQuery {
            kind: choice(&query.kind, &KINDS, "素材种类")?,
            mode: choice(&query.mode, &MODES, "练习方式")?,
            source: choice(&query.source, &SOURCES, "来源")?,
            status: choice(&query.status, &STATUSES, "状态")?,
            ..query.clone()
        };
        let limit = q.limit.unwrap_or(20).clamp(1, 100);
        let offset = q.offset.unwrap_or(0).max(0);
        let (mut items, total) = self.repository.records(&q, limit, offset).await?;
        for item in &mut items {
            if item.status == "completed" {
                item.percent = Some(attempt_percent(
                    item.objective_correct,
                    item.objective_total,
                    item.open_score,
                    item.open_total,
                ));
            }
        }
        Ok(PracticeRecordPage { items, total })
    }

    pub async fn stats(&self, query: &PracticeStatsQuery) -> AppResult<PracticeStats> {
        let q = PracticeStatsQuery {
            mode: choice(&query.mode, &MODES, "练习方式")?,
            kind: choice(&query.kind, &KINDS, "素材种类")?,
            source: choice(&query.source, &SOURCES, "来源")?,
            ..query.clone()
        };
        let attempts = self.repository.completed_attempts(&q).await?;
        // 看一个素材 / 一套题时列出全部题组（没做过的也在）；看全部时只列做过的
        let scoped = q.passage_id.is_some() || q.word_book_id.is_some() || q.set_id.is_some();
        let sets: Vec<(Id, String, String)> = self
            .repository
            .scope_sets(&q)
            .await?
            .into_iter()
            .filter(|s| scoped || attempts.iter().any(|a| a.set_id == s.set_id))
            .map(|s| (s.set_id, s.set_name, s.mode))
            .collect();
        let mut stats = summarize(&attempts, &sets);
        stats.unfinished = self.repository.unfinished_count(&q).await?;
        if !attempts.is_empty() {
            let questions = self.repository.scope_questions(&q).await?;
            let kinds: HashMap<Id, String> = questions
                .iter()
                .map(|x| (x.question_id, x.kind.clone()))
                .collect();
            let words: HashMap<Id, String> = questions
                .iter()
                .filter(|x| x.kind.starts_with("word_"))
                .filter_map(|x| x.word.clone().map(|w| (x.question_id, w)))
                .collect();
            stats.by_kind = kind_breakdown(attempts.iter().map(|a| &a.answers), &kinds);
            stats.wrong_words = wrong_words(&attempts, &words);
        }
        Ok(stats)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::passage::tests::seed_passage;
    use crate::test_support::memory_pool;

    #[test]
    fn percent_matches_the_result_card() {
        assert_eq!(attempt_percent(4, 16, None, None), 25.0);
        assert_eq!(attempt_percent(4, 4, Some(2), Some(4)), 75.0);
        // 开放题还没评分：只算客观题
        assert_eq!(attempt_percent(4, 4, None, Some(4)), 100.0);
        assert_eq!(attempt_percent(0, 0, None, None), 100.0);
    }

    /// 插一次作答：answers 是逐题结果 JSON
    async fn insert_attempt(
        pool: &SqlitePool,
        set_id: Id,
        passage_id: Id,
        plan_id: Option<Id>,
        completed: Option<(&str, i64, i64, &str)>,
    ) -> Id {
        let (status, completed_at, correct, total, answers) = match completed {
            Some((at, correct, total, answers)) => {
                ("completed", Some(at), correct, total, Some(answers))
            }
            None => ("in_progress", None, 0, 0, None),
        };
        sqlx::query(
            "INSERT INTO passage_attempts (set_id, passage_id, plan_id, mode, status, answers,
                 objective_correct, objective_total, active_time, started_at, completed_at)
             VALUES (?, ?, ?, 'reading', ?, ?, ?, ?, 60000, '2026-11-01T00:00:00.000Z', ?)",
        )
        .bind(set_id)
        .bind(passage_id)
        .bind(plan_id)
        .bind(status)
        .bind(answers)
        .bind(correct)
        .bind(total)
        .bind(completed_at)
        .execute(pool)
        .await
        .unwrap()
        .last_insert_rowid()
    }

    async fn question_ids(pool: &SqlitePool, set_id: Id) -> Vec<Id> {
        sqlx::query_scalar("SELECT id FROM passage_questions WHERE set_id = ? ORDER BY sort_order")
            .bind(set_id)
            .fetch_all(pool)
            .await
            .unwrap()
    }

    fn answers(q: &[Id], cloze_ok: [bool; 2], choice_ok: bool) -> String {
        serde_json::json!({
            "clozeResults": [
                { "questionId": q[0], "answer": "passport", "given": "passport", "correct": cloze_ok[0] },
                { "questionId": q[1], "answer": "customs", "given": "x", "correct": cloze_ok[1] },
            ],
            "questionResults": [
                { "questionId": q[2], "given": "1", "correct": choice_ok },
            ],
        })
        .to_string()
    }

    /// 计划里做的与自由练习都列出来、标来源；没做完的在前；按来源 / 状态筛选；成绩与统计同一口径
    #[tokio::test]
    async fn records_and_stats_of_a_passage() {
        let pool = memory_pool().await;
        let (passage_id, set_id) = seed_passage(&pool).await;
        let q = question_ids(&pool, set_id).await;
        sqlx::raw_sql(
            "INSERT INTO study_plans (id, name, description, status, created_at, updated_at)
             VALUES (880, '机场计划', '', 'normal', '2026-11-01T00:00:00.000Z', '2026-11-01T00:00:00.000Z')",
        )
        .execute(pool.as_ref())
        .await
        .unwrap();
        let first = insert_attempt(
            &pool,
            set_id,
            passage_id,
            None,
            Some((
                "2026-11-02T00:00:00.000Z",
                1,
                3,
                &answers(&q, [true, false], false),
            )),
        )
        .await;
        let second = insert_attempt(
            &pool,
            set_id,
            passage_id,
            Some(880),
            Some((
                "2026-11-03T00:00:00.000Z",
                3,
                3,
                &answers(&q, [true, true], true),
            )),
        )
        .await;
        let open = insert_attempt(&pool, set_id, passage_id, None, None).await;
        let service = PracticeRecordService::new(pool.clone());

        let page = service
            .records(&PracticeRecordQuery {
                passage_id: Some(passage_id),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(page.total, 3);
        let ids: Vec<Id> = page.items.iter().map(|r| r.attempt_id).collect();
        assert_eq!(ids, vec![open, second, first]);
        assert_eq!(page.items[0].status, "in_progress");
        assert_eq!(page.items[0].percent, None);
        assert_eq!(page.items[1].plan_name.as_deref(), Some("机场计划"));
        assert_eq!(page.items[1].percent, Some(100.0));
        assert_eq!(page.items[2].kind, "passage");
        assert_eq!(page.items[2].passage_title, "At the Airport");
        assert_eq!(page.items[2].set_name, "第 1 套");

        let free = service
            .records(&PracticeRecordQuery {
                source: Some("free".into()),
                status: Some("completed".into()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(
            free.items.iter().map(|r| r.attempt_id).collect::<Vec<_>>(),
            vec![first]
        );
        assert!(service
            .records(&PracticeRecordQuery {
                source: Some("plans".into()),
                ..Default::default()
            })
            .await
            .is_err());

        let stats = service
            .stats(&PracticeStatsQuery {
                passage_id: Some(passage_id),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(
            (stats.attempts, stats.unfinished, stats.total_time),
            (2, 1, 120000)
        );
        let third = 100.0 / 3.0;
        assert_eq!(stats.best_percent, Some(100.0));
        assert_eq!(stats.latest_percent, Some(100.0));
        assert!((stats.average_percent.unwrap() - (third + 100.0) / 2.0).abs() < 1e-9);
        assert_eq!(
            stats.trend.iter().map(|t| t.attempt_id).collect::<Vec<_>>(),
            vec![first, second]
        );
        assert_eq!(stats.sets.len(), 1);
        assert_eq!(
            (stats.sets[0].attempts, stats.sets[0].latest_percent),
            (2, Some(100.0))
        );
        // 选词填空 4 次对 3 次，选择 2 次对 1 次
        let rate = |k: &str| {
            stats
                .by_kind
                .iter()
                .find(|x| x.kind == k)
                .map(|x| (x.answered, x.rate))
        };
        assert_eq!(rate("cloze"), Some((4, 75.0)));
        assert_eq!(rate("choice"), Some((2, 50.0)));
        assert!(stats.wrong_words.is_empty());
    }

    /// 词汇本的题归到 word_book，标题用词汇本名；常错的词按错的次数排
    #[tokio::test]
    async fn word_book_vocab_records_and_wrong_words() {
        let pool = memory_pool().await;
        let (passage_id, set_id) = seed_passage(&pool).await;
        let q = question_ids(&pool, set_id).await;
        // 把这篇当成词汇本 970 的练习载体，题目改成词汇理解题
        sqlx::query("UPDATE passages SET word_book_id = 970 WHERE id = ?")
            .bind(passage_id)
            .execute(pool.as_ref())
            .await
            .unwrap();
        sqlx::query(
            "UPDATE passage_questions SET kind = 'word_meaning', word = 'passport' WHERE id = ?",
        )
        .bind(q[0])
        .execute(pool.as_ref())
        .await
        .unwrap();
        sqlx::query(
            "UPDATE passage_questions SET kind = 'word_context', word = 'customs' WHERE id = ?",
        )
        .bind(q[1])
        .execute(pool.as_ref())
        .await
        .unwrap();
        for (at, ok) in [
            ("2026-11-02T00:00:00.000Z", [true, false]),
            ("2026-11-03T00:00:00.000Z", [false, false]),
        ] {
            insert_attempt(
                &pool,
                set_id,
                passage_id,
                None,
                Some((at, 1, 3, &answers(&q, ok, true))),
            )
            .await;
        }
        let service = PracticeRecordService::new(pool.clone());
        let page = service
            .records(&PracticeRecordQuery {
                kind: Some("word_book".into()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(page.total, 2);
        assert_eq!(page.items[0].passage_title, "出国旅行");
        assert_eq!(page.items[0].word_book_id, Some(970));

        let stats = service
            .stats(&PracticeStatsQuery {
                word_book_id: Some(970),
                ..Default::default()
            })
            .await
            .unwrap();
        let words: Vec<(&str, i64, i64)> = stats
            .wrong_words
            .iter()
            .map(|w| (w.word.as_str(), w.wrong, w.total))
            .collect();
        assert_eq!(words, vec![("customs", 2, 2), ("passport", 1, 2)]);
    }

    /// 删了题组，它的作答就不再出现（级联删除）；看全部时没做过的题组不列
    #[tokio::test]
    async fn deleted_sets_leave_no_records() {
        let pool = memory_pool().await;
        let (passage_id, set_id) = seed_passage(&pool).await;
        let q = question_ids(&pool, set_id).await;
        insert_attempt(
            &pool,
            set_id,
            passage_id,
            None,
            Some((
                "2026-11-02T00:00:00.000Z",
                3,
                3,
                &answers(&q, [true, true], true),
            )),
        )
        .await;
        let service = PracticeRecordService::new(pool.clone());
        assert_eq!(
            service
                .stats(&PracticeStatsQuery::default())
                .await
                .unwrap()
                .sets
                .len(),
            1
        );
        sqlx::query("DELETE FROM passage_question_sets WHERE id = ?")
            .bind(set_id)
            .execute(pool.as_ref())
            .await
            .unwrap();
        let page = service
            .records(&PracticeRecordQuery::default())
            .await
            .unwrap();
        assert_eq!(page.total, 0);
        let stats = service.stats(&PracticeStatsQuery::default()).await.unwrap();
        assert_eq!((stats.attempts, stats.sets.len()), (0, 0));
    }
}
