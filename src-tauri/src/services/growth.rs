//! 学习成长（首页激励，D87）：把各种练习的成果汇成只会往上走的累计数。
//!
//! - 认识的词：拼写练过（含点了「我已掌握」跳过的）、词汇理解题答对过，按单词去重；会写的是其中拼写到过掌握的。
//! - 只见过：读完 / 听完的短文与片段里的重点词，还不算认识的（只显示在分段条上，不进大数字）。
//! - 读过的英文：每读完 / 听完一次加上这篇的词数；学习时长含计划里的练习与素材上自由做的题组。
//! - 按周（周一开始）给出这周新增与累计，首页画成周柱状图。

use crate::error::AppResult;
use crate::repositories::growth_repository::{GrowthAttemptRow, GrowthRepository};
use crate::repositories::passage_repository::scored_questions;
use crate::repositories::practice_metrics::streak_days;
use crate::repositories::practice_record_repository::PracticeRecordRepository;
use crate::services::practice_records::attempt_percent;
use crate::types::passage::PracticeStatsQuery;
use crate::types::{GrowthHighlight, GrowthMilestone, GrowthWeek, LearningGrowth};
use chrono::{Datelike, Duration, NaiveDate};
use sqlx::SqlitePool;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// 词汇量里程碑
pub const MILESTONES: [i64; 16] = [
    10, 20, 50, 100, 150, 200, 300, 500, 800, 1000, 1500, 2000, 3000, 5000, 8000, 10000,
];
/// 按周画几周
pub const WEEKS: i64 = 12;
/// 进步之星：同一套题至少提高多少个百分点、最近多少天内做过才算
const IMPROVE_MIN: f64 = 10.0;
const IMPROVE_RECENT_DAYS: i64 = 30;

/// 汇总的原始数据（都是本地日期）
#[derive(Default)]
pub struct GrowthInput {
    /// (单词, 学过的日期, 学会的日期)
    pub progress: Vec<(String, String, Option<String>)>,
    /// 词汇理解题答对的 (单词, 日期)
    pub vocab_correct: Vec<(String, String)>,
    /// 读完的短文里的重点词 (单词, 日期)
    pub seen: Vec<(String, String)>,
    /// 读完 / 听完的每一次 (日期, 短文, 词数)
    pub reading: Vec<(String, i64, i64)>,
    /// 每天的学习时长 (日期, 毫秒)
    pub time: Vec<(String, i64)>,
    pub attempts: Vec<GrowthAttemptRow>,
    /// 已删除的题组作答的成绩 (题组, 百分比, 完成时刻 UTC)（D93；高分徽章用）
    pub archived_scores: Vec<(i64, f64, String)>,
    pub corrected_words: i64,
    /// 算数的对话练习（D92）的日期：说了几句、用上了练习词汇，同一份素材一天一次
    pub dialogues: Vec<String>,
}

/// 每周目标：一周里有几天、每天学满多久，这周就算达标（好习惯徽章与首页「本周目标」）
pub const GOAL_DAYS_PER_WEEK: usize = 3;
pub const GOAL_DAY_MS: i64 = 10 * 60 * 1000;

pub fn week_of(d: NaiveDate) -> NaiveDate {
    d - Duration::days(d.weekday().num_days_from_monday() as i64)
}

/// 学满时长的日子（先后排好）
pub fn goal_days(time: &[(String, i64)]) -> Vec<NaiveDate> {
    let mut days: Vec<NaiveDate> = time
        .iter()
        .filter(|(_, ms)| *ms >= GOAL_DAY_MS)
        .filter_map(|(d, _)| date(d))
        .collect();
    days.sort();
    days.dedup();
    days
}

/// 达标的周：每个达标周记它达标的那天（这周第 3 个学满的日子）
pub fn goal_weeks(time: &[(String, i64)]) -> Vec<NaiveDate> {
    let mut by_week: BTreeMap<NaiveDate, Vec<NaiveDate>> = BTreeMap::new();
    for d in goal_days(time) {
        by_week.entry(week_of(d)).or_default().push(d);
    }
    by_week
        .values()
        .filter_map(|days| days.get(GOAL_DAYS_PER_WEEK - 1).copied())
        .collect()
}

fn date(s: &str) -> Option<NaiveDate> {
    crate::time::parse_date(s)
}

/// 开放题还没评出分数（评分中或评分失败）的作答：成绩暂时只按客观题算，不能拿来算高分与进步
pub fn awaiting_grade(a: &GrowthAttemptRow) -> bool {
    a.open_total.is_some_and(|t| t > 0) && a.open_score.is_none()
}

/// 汇总（纯函数）
pub fn build(input: &GrowthInput, today: NaiveDate) -> LearningGrowth {
    // 认识：每个词最早的日期
    let mut known: HashMap<String, NaiveDate> = HashMap::new();
    let mut mastered = 0;
    let mut add_known = |w: &str, d: Option<NaiveDate>| {
        let Some(d) = d else { return };
        known
            .entry(w.to_string())
            .and_modify(|x| *x = (*x).min(d))
            .or_insert(d);
    };
    for (w, learned, m) in &input.progress {
        add_known(w, date(learned));
        if m.is_some() {
            mastered += 1;
        }
    }
    for (w, d) in &input.vocab_correct {
        add_known(&w.to_lowercase(), date(d));
    }
    let seen_only = input
        .seen
        .iter()
        .map(|(w, _)| w.to_lowercase())
        .collect::<HashSet<_>>()
        .into_iter()
        .filter(|w| !known.contains_key(w))
        .count() as i64;

    // 里程碑：第 n 个词是哪天认识的
    let mut known_dates: Vec<NaiveDate> = known.values().copied().collect();
    known_dates.sort();
    let total_known = known_dates.len() as i64;
    let mut milestones = Vec::new();
    let mut upcoming = 0;
    for m in MILESTONES {
        if m <= total_known {
            milestones.push(GrowthMilestone {
                count: m,
                reached_date: Some(crate::time::format_date(known_dates[(m - 1) as usize])),
            });
        } else if upcoming < 2 {
            upcoming += 1;
            milestones.push(GrowthMilestone {
                count: m,
                reached_date: None,
            });
        }
    }

    // 按周：这周新增与累计
    let this_week = week_of(today);
    let first_week = this_week - Duration::weeks(WEEKS - 1);
    #[derive(Default, Clone, Copy)]
    struct Bucket {
        known: i64,
        words: i64,
        ms: i64,
        passages: i64,
    }
    let mut buckets: BTreeMap<NaiveDate, Bucket> = BTreeMap::new();
    let mut before = Bucket::default();
    let mut put = |d: NaiveDate, f: &dyn Fn(&mut Bucket)| {
        let w = week_of(d);
        if w < first_week {
            f(&mut before);
        } else {
            f(buckets.entry(w).or_default());
        }
    };
    for d in &known_dates {
        put(*d, &|b| b.known += 1);
    }
    let mut words_read = 0;
    for (d, _, n) in &input.reading {
        words_read += n;
        if let Some(d) = date(d) {
            put(d, &|b| {
                b.words += n;
                b.passages += 1;
            });
        }
    }
    let mut total_ms = 0;
    let mut study_dates = Vec::new();
    for (d, ms) in &input.time {
        total_ms += ms;
        if let Some(d) = date(d) {
            study_dates.push(d);
            put(d, &|b| b.ms += ms);
        }
    }
    let mut weeks = Vec::new();
    let mut acc = before;
    for i in 0..WEEKS {
        let w = first_week + Duration::weeks(i);
        let b = buckets.get(&w).copied().unwrap_or_default();
        acc.known += b.known;
        acc.words += b.words;
        acc.ms += b.ms;
        weeks.push(GrowthWeek {
            start: crate::time::format_date(w),
            known_new: b.known,
            known_total: acc.known,
            words_read_new: b.words,
            words_read_total: acc.words,
            active_ms_new: b.ms,
            active_ms_total: acc.ms,
            passages_new: b.passages,
        });
    }
    let known_this_week = weeks.last().map(|w| w.known_new).unwrap_or(0);
    let known_last_week = weeks.iter().rev().nth(1).map(|w| w.known_new).unwrap_or(0);

    let first_study_date = study_dates
        .iter()
        .copied()
        .chain(known_dates.first().copied())
        .min()
        .map(crate::time::format_date);
    let week_study_dates = study_dates
        .iter()
        .filter(|d| **d >= this_week && **d <= today)
        .map(|d| crate::time::format_date(*d))
        .collect();

    LearningGrowth {
        known: total_known,
        mastered,
        seen_only,
        known_this_week,
        known_last_week,
        milestones,
        words_read,
        passages_read: input
            .reading
            .iter()
            .map(|r| r.1)
            .collect::<HashSet<_>>()
            .len() as i64,
        total_active_ms: total_ms,
        study_days: study_dates.len() as i64,
        first_study_date,
        streak_days: streak_days(&study_dates, today),
        week_study_dates,
        week_goal_dates: goal_days(&input.time)
            .into_iter()
            .filter(|d| *d >= this_week && *d <= today)
            .map(crate::time::format_date)
            .collect(),
        goal_weeks: goal_weeks(&input.time).len() as i64,
        weeks,
        highlights: highlights(&input.attempts, input.corrected_words, today),
    }
}

/// 进步之星：最近做过、成绩比第一次高得最多的两套题，再加上「曾经写错现在会写」
pub fn highlights(
    attempts: &[GrowthAttemptRow],
    corrected_words: i64,
    today: NaiveDate,
) -> Vec<GrowthHighlight> {
    let mut by_set: BTreeMap<i64, Vec<&GrowthAttemptRow>> = BTreeMap::new();
    for a in attempts.iter().filter(|a| !awaiting_grade(a)) {
        by_set.entry(a.set_id).or_default().push(a);
    }
    let pct = |a: &GrowthAttemptRow| {
        attempt_percent(
            a.objective_correct,
            a.objective_total,
            a.open_score,
            a.open_total,
        )
    };
    let recent = today - Duration::days(IMPROVE_RECENT_DAYS);
    let mut improved: Vec<(f64, GrowthHighlight)> = by_set
        .values()
        .filter(|list| list.len() >= 2)
        .filter_map(|list| {
            let (first, last) = (list[0], list[list.len() - 1]);
            let last_day = crate::time::local_date_of(&last.completed_at)?;
            let (from, to) = (pct(first), pct(last));
            (last_day >= recent && to - from >= IMPROVE_MIN).then(|| {
                (
                    to - from,
                    GrowthHighlight {
                        kind: "set_improved".into(),
                        title: last.material_title.clone(),
                        set_name: Some(last.set_name.clone()),
                        mode: Some(last.mode.clone()),
                        from_percent: Some(from),
                        to_percent: Some(to),
                        count: None,
                        passage_id: Some(last.passage_id),
                        word_book_id: last.word_book_id,
                    },
                )
            })
        })
        .collect();
    improved.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut out: Vec<GrowthHighlight> = improved.into_iter().take(2).map(|(_, h)| h).collect();
    if corrected_words > 0 {
        out.push(GrowthHighlight {
            kind: "corrected_words".into(),
            title: "曾经写错的词".into(),
            set_name: None,
            mode: None,
            from_percent: None,
            to_percent: None,
            count: Some(corrected_words),
            passage_id: None,
            word_book_id: None,
        });
    }
    out
}

pub struct GrowthService {
    repository: GrowthRepository,
    records: PracticeRecordRepository,
}

impl GrowthService {
    pub fn new(pool: Arc<SqlitePool>) -> Self {
        Self {
            repository: GrowthRepository::new(pool.clone()),
            records: PracticeRecordRepository::new(pool),
        }
    }

    pub async fn growth(&self) -> AppResult<LearningGrowth> {
        Ok(build(&self.input().await?, crate::time::local_today()))
    }

    /// 汇总用的原始数据（徽章也用它）
    pub async fn input(&self) -> AppResult<GrowthInput> {
        let vocab = PracticeStatsQuery {
            mode: Some("vocab".into()),
            ..Default::default()
        };
        let words: HashMap<i64, String> = self
            .records
            .scope_questions(&vocab)
            .await?
            .into_iter()
            .filter_map(|q| q.word.map(|w| (q.question_id, w)))
            .collect();
        let mut vocab_correct = Vec::new();
        for a in self.records.completed_attempts(&vocab).await? {
            let Some(day) = crate::time::local_date_of(&a.completed_at) else {
                continue;
            };
            for (qid, got, full) in scored_questions(&a.answers) {
                if let (Some(w), true) = (words.get(&qid), full > 0 && got >= full) {
                    vocab_correct.push((w.trim().to_string(), crate::time::format_date(day)));
                }
            }
        }
        Ok(GrowthInput {
            progress: self.repository.word_progress().await?,
            vocab_correct,
            seen: self.repository.seen_words().await?,
            reading: self.repository.reading_completions().await?,
            time: self.repository.daily_time().await?,
            attempts: self.repository.completed_attempts().await?,
            archived_scores: self.repository.archived_scores().await?,
            corrected_words: self.repository.corrected_words().await?,
            dialogues: self
                .repository
                .counted_dialogues(crate::services::badges::DIALOGUE_MIN_SENTENCES)
                .await?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        crate::time::parse_date(s).unwrap()
    }

    fn attempt(set_id: i64, correct: i64, at: &str) -> GrowthAttemptRow {
        GrowthAttemptRow {
            set_id,
            set_name: "第 1 套".into(),
            mode: "reading".into(),
            passage_id: 7,
            material_title: "A Day at the Zoo".into(),
            word_book_id: None,
            objective_correct: correct,
            objective_total: 10,
            open_score: None,
            open_total: None,
            completed_at: at.into(),
        }
    }

    #[test]
    fn known_words_come_from_spelling_and_vocab_questions() {
        let today = d("2026-11-27"); // 周五
        let input = GrowthInput {
            progress: vec![
                ("cat".into(), "2026-11-02".into(), Some("2026-11-10".into())),
                ("dog".into(), "2026-11-25".into(), None),
            ],
            // Cat 大小写不同也是同一个词；更早答对时取更早的日期
            vocab_correct: vec![
                ("Cat".into(), "2026-11-01".into()),
                ("lion".into(), "2026-11-24".into()),
            ],
            seen: vec![
                ("lion".into(), "2026-11-20".into()),
                ("zebra".into(), "2026-11-20".into()),
            ],
            reading: vec![("2026-11-20".into(), 1, 100), ("2026-11-26".into(), 1, 100)],
            time: vec![
                ("2026-11-25".into(), 60_000),
                ("2026-11-26".into(), 120_000),
                ("2026-11-27".into(), 30_000),
            ],
            ..Default::default()
        };
        let g = build(&input, today);
        assert_eq!(g.known, 3);
        assert_eq!(g.mastered, 1);
        assert_eq!(g.seen_only, 1, "zebra 只见过；lion 答对过算认识");
        assert_eq!(g.words_read, 200);
        assert_eq!(g.passages_read, 1, "同一篇读两次算一篇");
        assert_eq!(g.total_active_ms, 210_000);
        assert_eq!(g.study_days, 3);
        assert_eq!(g.streak_days, 3);
        assert_eq!(
            g.week_study_dates,
            vec!["2026-11-25", "2026-11-26", "2026-11-27"]
        );
        assert_eq!(g.first_study_date.as_deref(), Some("2026-11-01"));
        // 每天都不到 10 分钟：本周目标还是 0 天
        assert!(g.week_goal_dates.is_empty());
        assert_eq!(g.goal_weeks, 0);
        // 这周（11-23 起）新认识 dog、lion；上周（11-16 起）没有
        assert_eq!(g.known_this_week, 2);
        assert_eq!(g.known_last_week, 0);
        assert_eq!(g.weeks.len(), WEEKS as usize);
        let last = g.weeks.last().unwrap();
        assert_eq!(last.start, "2026-11-23");
        assert_eq!((last.known_new, last.known_total), (2, 3));
        assert_eq!((last.words_read_new, last.words_read_total), (100, 200));
        assert_eq!(last.active_ms_total, 210_000);
        // 累计只增不减
        assert!(g
            .weeks
            .windows(2)
            .all(|w| w[0].known_total <= w[1].known_total));
        // 3 个词：还没到第一个里程碑，给出接下来两个
        assert_eq!(
            g.milestones,
            vec![
                GrowthMilestone {
                    count: 10,
                    reached_date: None
                },
                GrowthMilestone {
                    count: 20,
                    reached_date: None
                }
            ]
        );
    }

    #[test]
    fn milestones_record_the_day_they_were_reached() {
        let progress = (0..12)
            .map(|i| (format!("w{i}"), format!("2026-11-{:02}", i + 1), None))
            .collect();
        let g = build(
            &GrowthInput {
                progress,
                ..Default::default()
            },
            d("2026-11-27"),
        );
        assert_eq!(
            g.milestones[0],
            GrowthMilestone {
                count: 10,
                reached_date: Some("2026-11-10".into())
            }
        );
        assert_eq!(g.milestones.len(), 3, "达到的 10，加上接下来的 20、50");
        assert_eq!(g.milestones[1].count, 20);
    }

    /// 练习更新记忆等级时记下成长：学过、到掌握时记学会日期（之后忘了也不减）；跳过的只算学过
    #[tokio::test]
    async fn practice_records_progress_that_only_grows() {
        use crate::services::srs::{apply_session_results, Outcome};
        let pool = crate::test_support::memory_pool().await;
        let fx = crate::test_support::seed_schedule(&pool, 3).await;
        for w in &fx.word_ids {
            sqlx::query("INSERT INTO study_plan_words (plan_id, word_id) VALUES (?, ?)")
                .bind(fx.plan_id)
                .bind(w)
                .execute(pool.as_ref())
                .await
                .unwrap();
        }
        let (a, b, c) = (fx.word_ids[0], fx.word_ids[1], fx.word_ids[2]);
        let mut day = d("2026-11-01");
        let mut conn = pool.acquire().await.unwrap();
        apply_session_results(
            &mut conn,
            fx.plan_id,
            &[
                (a, Outcome::Learned { easy: true }),
                (b, Outcome::Learned { easy: false }),
            ],
            day,
        )
        .await
        .unwrap();
        // a 复习三次都写对 → 4 级（掌握），之后写错回 1 级：学会日期留着
        for correct in [true, true, true, false] {
            day += Duration::days(7);
            apply_session_results(
                &mut conn,
                fx.plan_id,
                &[(a, Outcome::Reviewed { correct })],
                day,
            )
            .await
            .unwrap();
        }
        GrowthRepository::record_known_conn(&mut conn, &[c], "2026-11-02")
            .await
            .unwrap();
        drop(conn);

        let progress = GrowthRepository::new(pool.clone())
            .word_progress()
            .await
            .unwrap();
        let get = |k: &str| progress.iter().find(|p| p.0 == k).cloned().unwrap();
        assert_eq!(
            get("word1"),
            (
                "word1".into(),
                "2026-11-01".into(),
                Some("2026-11-22".into())
            )
        );
        assert_eq!(get("word2").2, None);
        assert_eq!(get("word3"), ("word3".into(), "2026-11-02".into(), None));

        let g = GrowthService::new(pool).growth().await.unwrap();
        assert_eq!((g.known, g.mastered), (3, 1));
    }

    /// 突击学完直接到掌握等级，但只有首答全对的才记「会写」（D93）
    #[tokio::test]
    async fn sprint_counts_as_spelled_only_when_right_first_time() {
        use crate::services::srs::{apply_session_results, Outcome};
        let pool = crate::test_support::memory_pool().await;
        let fx = crate::test_support::seed_schedule(&pool, 2).await;
        sqlx::query("UPDATE study_plans SET practice_mode = 'sprint' WHERE id = ?")
            .bind(fx.plan_id)
            .execute(pool.as_ref())
            .await
            .unwrap();
        for w in &fx.word_ids {
            sqlx::query("INSERT INTO study_plan_words (plan_id, word_id) VALUES (?, ?)")
                .bind(fx.plan_id)
                .bind(w)
                .execute(pool.as_ref())
                .await
                .unwrap();
        }
        let mut conn = pool.acquire().await.unwrap();
        apply_session_results(
            &mut conn,
            fx.plan_id,
            &[
                (fx.word_ids[0], Outcome::Learned { easy: true }),
                (fx.word_ids[1], Outcome::Learned { easy: false }),
            ],
            d("2026-11-20"),
        )
        .await
        .unwrap();
        drop(conn);
        let mut progress = GrowthRepository::new(pool.clone())
            .word_progress()
            .await
            .unwrap();
        progress.sort();
        assert_eq!(progress[0].2.as_deref(), Some("2026-11-20"));
        assert_eq!(progress[1].2, None, "当场写错过的不算会写");
        let boxes: Vec<i64> = sqlx::query_scalar(
            "SELECT srs_box FROM study_plan_words WHERE plan_id = ? ORDER BY word_id",
        )
        .bind(fx.plan_id)
        .fetch_all(pool.as_ref())
        .await
        .unwrap();
        assert_eq!(boxes, vec![4, 4], "记忆等级照旧（计划能完成）");
    }

    #[test]
    fn highlights_pick_recent_real_improvements() {
        let today = d("2026-11-27");
        let attempts = vec![
            attempt(1, 5, "2026-11-20T02:00:00.000Z"),
            attempt(1, 9, "2026-11-26T02:00:00.000Z"),
            // 只提高 5 个百分点：不算
            attempt(2, 5, "2026-11-20T02:00:00.000Z"),
            attempt(2, 5, "2026-11-21T02:00:00.000Z"),
            // 进步大但很久以前：不算
            attempt(3, 1, "2026-08-01T02:00:00.000Z"),
            attempt(3, 10, "2026-08-02T02:00:00.000Z"),
        ];
        let h = highlights(&attempts, 4, today);
        assert_eq!(h.len(), 2);
        assert_eq!(h[0].kind, "set_improved");
        assert_eq!(
            (h[0].from_percent, h[0].to_percent),
            (Some(50.0), Some(90.0))
        );
        assert_eq!(h[1].kind, "corrected_words");
        assert_eq!(h[1].count, Some(4));
        assert!(highlights(&[], 0, today).is_empty());
    }
}
