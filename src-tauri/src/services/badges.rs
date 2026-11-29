//! 徽章（首页激励，D88）：七枚会升级的徽章，各 5 级（青铜 → 钻石）；「对话」是 D92 加的。
//!
//! 设计（门槛按「每周学 3–4 天、每天 20 分钟左右」估算）：
//! - 1 级大约一两周拿到（要真的学几次，不是点一下就有），2 级约一个月，3 级约三个月，4 级约半年，5 级一年左右；
//!   任何时候都有一个看得见的下一级。
//! - 只数真的进步，刷不出来：阅读按不同的篇、高分按不同的题组、跟读同一句同一天只算一次；
//!   好习惯按「一周 3 天、每天学满 10 分钟」的达标周算，断一天不清零。
//! - 按已有的学习记录现算；到了某一级就记进 `badges_earned`（编号 `<徽章>_<级>`），之后一直算数（删了素材也不收回）。

use crate::error::AppResult;
use crate::repositories::growth_repository::GrowthRepository;
use crate::services::growth::{awaiting_grade, goal_weeks, GrowthInput, GrowthService};
use crate::services::practice_records::attempt_percent;
use crate::types::{Badge, BadgeOverview};
use chrono::NaiveDate;
use sqlx::SqlitePool;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// 级数
pub const LEVELS: usize = 5;
/// 高分：题组得分（百分比）
pub const HIGH_SCORE: f64 = 90.0;
/// 读得好的跟读：分数
pub const GOOD_READING: i64 = 80;
/// 算数的对话练习：学生至少说了几句
pub const DIALOGUE_MIN_SENTENCES: i64 = 5;

const HOUR: i64 = 60 * 60 * 1000;

pub struct TrackDef {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub unit: &'static str,
    pub targets: [i64; LEVELS],
}

/// 七枚徽章（显示顺序）。编号写进了数据库，发布后不要改
pub const TRACKS: [TrackDef; 7] = [
    TrackDef {
        id: "habit",
        name: "好习惯",
        description: "一周里有 3 天、每天学满 10 分钟，这周就达标",
        unit: "周",
        targets: [2, 6, 15, 30, 50],
    },
    TrackDef {
        id: "time",
        name: "用功",
        description: "累计认真学习的时间（暂停的不算）",
        unit: "小时",
        targets: [2 * HOUR, 8 * HOUR, 20 * HOUR, 40 * HOUR, 80 * HOUR],
    },
    TrackDef {
        id: "vocab",
        name: "词汇量",
        description: "认识的英语单词：拼写练过或词汇题答对过",
        unit: "个词",
        targets: [30, 100, 300, 600, 1000],
    },
    TrackDef {
        id: "reading",
        name: "阅读",
        description: "读完或听完的短文、场景片段，同一篇只算一次",
        unit: "篇",
        targets: [3, 10, 30, 60, 100],
    },
    TrackDef {
        id: "score",
        name: "高分",
        description: "题组得到 90 分以上，同一套题只算一次",
        unit: "套",
        targets: [2, 6, 15, 30, 50],
    },
    TrackDef {
        id: "speak",
        name: "发音",
        description: "跟读得到 80 分以上，同一句一天只算一次",
        unit: "句",
        targets: [20, 80, 200, 500, 1000],
    },
    TrackDef {
        id: "dialogue",
        name: "对话",
        description: "和 AI 老师对话练习，说了 5 句以上、用上了练习词汇，同一份素材一天只算一次",
        unit: "次",
        targets: [2, 8, 20, 40, 80],
    },
];

/// 某一级在数据库里的编号
pub fn level_id(track: &str, level: usize) -> String {
    format!("{track}_{level}")
}

/// 每枚徽章的进展：按日期排好的 (日期, 加多少)
pub type Series = Vec<(NaiveDate, i64)>;

/// 从汇总的原始数据算各枚徽章的进展（纯函数）；`good_readings` 是读得好的跟读的日期
pub fn series(input: &GrowthInput, good_readings: &[String]) -> HashMap<&'static str, Series> {
    let date = |s: &str| crate::time::parse_date(s);
    let ones = |mut dates: Vec<NaiveDate>| -> Series {
        dates.sort();
        dates.into_iter().map(|d| (d, 1)).collect()
    };

    // 词汇量：每个词最早的日期
    let mut known: HashMap<String, NaiveDate> = HashMap::new();
    let words = input
        .progress
        .iter()
        .map(|(w, d, _)| (w.to_lowercase(), d))
        .chain(
            input
                .vocab_correct
                .iter()
                .map(|(w, d)| (w.to_lowercase(), d)),
        );
    for (w, d) in words {
        if let Some(d) = date(d) {
            known.entry(w).and_modify(|x| *x = (*x).min(d)).or_insert(d);
        }
    }

    // 阅读：每篇第一次读完的日期
    let mut passages: HashMap<i64, NaiveDate> = HashMap::new();
    for (d, passage, _) in &input.reading {
        if let Some(d) = date(d) {
            passages
                .entry(*passage)
                .and_modify(|x| *x = (*x).min(d))
                .or_insert(d);
        }
    }

    // 高分：每套题第一次 90 分以上的日期
    // 开放题还没评出分数的不算（成绩只按客观题算会偏高）；已删除的作答从归档补上（D93）
    let mut sets: HashMap<i64, NaiveDate> = HashMap::new();
    let mut high = |set_id: i64, day: Option<NaiveDate>| {
        if let Some(d) = day {
            sets.entry(set_id)
                .and_modify(|x| *x = (*x).min(d))
                .or_insert(d);
        }
    };
    for a in input.attempts.iter().filter(|a| !awaiting_grade(a)) {
        let pct = attempt_percent(
            a.objective_correct,
            a.objective_total,
            a.open_score,
            a.open_total,
        );
        if pct >= HIGH_SCORE {
            high(a.set_id, crate::time::local_date_of(&a.completed_at));
        }
    }
    for (set_id, pct, at) in &input.archived_scores {
        if *pct >= HIGH_SCORE {
            high(*set_id, crate::time::local_date_of(at));
        }
    }

    let mut time: Series = input
        .time
        .iter()
        .filter_map(|(d, ms)| date(d).map(|d| (d, *ms)))
        .collect();
    time.sort();

    HashMap::from([
        ("habit", ones(goal_weeks(&input.time))),
        ("time", time),
        ("vocab", ones(known.into_values().collect())),
        ("reading", ones(passages.into_values().collect())),
        ("score", ones(sets.into_values().collect())),
        (
            "speak",
            ones(good_readings.iter().filter_map(|d| date(d)).collect()),
        ),
        (
            "dialogue",
            ones(input.dialogues.iter().filter_map(|d| date(d)).collect()),
        ),
    ])
}

/// 累计到 `target` 的那天
fn reached_on(series: &Series, target: i64) -> Option<NaiveDate> {
    let mut sum = 0;
    series.iter().find_map(|(d, n)| {
        sum += n;
        (sum >= target).then_some(*d)
    })
}

/// 全部徽章的状态（纯函数）：`earned` 是已经记下的 (编号 → (日期, 看过没有))；
/// 返回徽章与这次新到的级（要记下的 (编号, 日期)）
pub fn evaluate(
    all: &HashMap<&'static str, Series>,
    earned: &HashMap<String, (String, bool)>,
) -> (Vec<Badge>, Vec<(String, String)>) {
    let mut fresh = Vec::new();
    let empty = Series::new();
    let badges = TRACKS
        .iter()
        .map(|t| {
            let s = all.get(t.id).unwrap_or(&empty);
            let current: i64 = s.iter().map(|(_, n)| n).sum();
            let mut is_new = false;
            let level_dates: Vec<Option<String>> = t
                .targets
                .iter()
                .enumerate()
                .map(|(i, target)| {
                    let id = level_id(t.id, i + 1);
                    if let Some((date, seen)) = earned.get(&id) {
                        is_new |= !seen;
                        return Some(date.clone());
                    }
                    let date = crate::time::format_date(reached_on(s, *target)?);
                    fresh.push((id, date.clone()));
                    is_new = true;
                    Some(date)
                })
                .collect();
            // 到过的级一直算数：最高的那一级就是现在的级
            let level = level_dates
                .iter()
                .rposition(Option::is_some)
                .map_or(0, |i| i + 1) as i64;
            Badge {
                id: t.id.into(),
                name: t.name.into(),
                description: t.description.into(),
                unit: t.unit.into(),
                current,
                targets: t.targets.to_vec(),
                level,
                level_dates,
                is_new,
            }
        })
        .collect();
    (badges, fresh)
}

pub struct BadgeService {
    pool: Arc<SqlitePool>,
    repository: GrowthRepository,
}

impl BadgeService {
    pub fn new(pool: Arc<SqlitePool>) -> Self {
        Self {
            repository: GrowthRepository::new(pool.clone()),
            pool,
        }
    }

    /// 全部徽章；顺便记下新到的级
    pub async fn overview(&self) -> AppResult<BadgeOverview> {
        let input = GrowthService::new(self.pool.clone()).input().await?;
        self.overview_with(&input).await
    }

    /// 同 `overview`，用已经读好的汇总数据（同一次请求里不重复读）
    pub async fn overview_with(&self, input: &GrowthInput) -> AppResult<BadgeOverview> {
        let readings = self.repository.good_readings(GOOD_READING).await?;
        let all = series(input, &readings);
        let earned: HashMap<String, (String, bool)> = self
            .repository
            .earned_badges()
            .await?
            .into_iter()
            .map(|(id, date, seen)| (id, (date, seen)))
            .collect();
        let (badges, fresh) = evaluate(&all, &earned);
        if !fresh.is_empty() {
            self.repository.add_earned(&fresh).await?;
        }
        Ok(BadgeOverview {
            earned: badges.iter().map(|b| b.level).sum(),
            total: (TRACKS.len() * LEVELS) as i64,
            badges,
        })
    }

    /// 看过了（庆祝弹窗关掉、徽章页打开）：`ids` 是徽章编号，它的各级都算看过
    pub async fn mark_seen(&self, ids: &[String]) -> AppResult<u64> {
        let known: HashSet<&str> = TRACKS.iter().map(|t| t.id).collect();
        let levels: Vec<String> = ids
            .iter()
            .filter(|id| known.contains(id.as_str()))
            .flat_map(|id| (1..=LEVELS).map(move |l| level_id(id, l)))
            .collect();
        self.repository.mark_seen(&levels).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repositories::growth_repository::GrowthAttemptRow;

    fn d(s: &str) -> NaiveDate {
        crate::time::parse_date(s).unwrap()
    }

    fn attempt(set_id: i64, correct: i64, at: &str) -> GrowthAttemptRow {
        GrowthAttemptRow {
            set_id,
            set_name: "第 1 套".into(),
            mode: "reading".into(),
            passage_id: 1,
            material_title: "短文".into(),
            word_book_id: None,
            objective_correct: correct,
            objective_total: 10,
            open_score: None,
            open_total: None,
            completed_at: at.into(),
        }
    }

    fn badge<'a>(badges: &'a [Badge], id: &str) -> &'a Badge {
        badges.iter().find(|b| b.id == id).unwrap()
    }

    #[test]
    fn tracks_climb_steadily() {
        let mut ids: Vec<&str> = TRACKS.iter().map(|t| t.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), TRACKS.len());
        // 每一级都比上一级难得多（至少 1.6 倍），不会连着几级一起拿到
        for t in &TRACKS {
            assert!(
                t.targets
                    .windows(2)
                    .all(|w| w[1] as f64 >= w[0] as f64 * 1.6),
                "{}",
                t.id
            );
        }
    }

    /// 只数真的进步：重复读同一篇、重做同一套、同一天反复跟读同一句都只算一次；不到 10 分钟的日子不算达标
    #[test]
    fn repeats_do_not_count_twice() {
        let input = GrowthInput {
            reading: vec![
                ("2026-11-02".into(), 1, 100),
                ("2026-11-03".into(), 1, 100),
                ("2026-11-04".into(), 2, 100),
            ],
            attempts: vec![
                attempt(1, 9, "2026-11-02T02:00:00.000Z"),
                attempt(1, 10, "2026-11-03T02:00:00.000Z"),
                attempt(2, 8, "2026-11-03T02:00:00.000Z"),
            ],
            time: vec![
                // 第一周：三天学满 → 达标；第二周两天学满、一天只学了 5 分钟 → 不达标
                ("2026-11-02".into(), GOAL),
                ("2026-11-04".into(), GOAL),
                ("2026-11-06".into(), GOAL),
                ("2026-11-09".into(), GOAL),
                ("2026-11-10".into(), GOAL),
                ("2026-11-11".into(), 5 * 60 * 1000),
            ],
            ..Default::default()
        };
        let s = series(&input, &["2026-11-02".into(), "2026-11-03".into()]);
        let sum = |id: &str| s[id].iter().map(|(_, n)| n).sum::<i64>();
        assert_eq!(sum("reading"), 2);
        assert_eq!(sum("score"), 1);
        assert_eq!(sum("habit"), 1);
        assert_eq!(
            s["habit"],
            vec![(d("2026-11-06"), 1)],
            "这周第 3 个学满的日子达标"
        );
        assert_eq!(sum("speak"), 2);
    }

    const GOAL: i64 = crate::services::growth::GOAL_DAY_MS;

    #[test]
    fn levels_are_dated_and_never_taken_back() {
        let progress = (0..40)
            .map(|i| (format!("w{i}"), format!("2026-11-{:02}", i / 2 + 1), None))
            .collect();
        let input = GrowthInput {
            progress,
            ..Default::default()
        };
        let (badges, fresh) = evaluate(&series(&input, &[]), &HashMap::new());
        let vocab = badge(&badges, "vocab");
        assert_eq!((vocab.current, vocab.level), (40, 1));
        assert!(vocab.is_new);
        // 第 30 个词是 11-15 认识的
        assert_eq!(fresh, vec![("vocab_1".into(), "2026-11-15".into())]);
        assert_eq!(vocab.level_dates[0].as_deref(), Some("2026-11-15"));
        assert!(vocab.level_dates[1].is_none());
        assert_eq!(badge(&badges, "reading").level, 0);

        // 记下并看过之后：数变少了（删了素材）也不降级，不再是新的，也不重复记
        let earned = HashMap::from([("vocab_1".to_string(), ("2026-11-15".to_string(), true))]);
        let (badges, fresh) = evaluate(&series(&GrowthInput::default(), &[]), &earned);
        assert!(fresh.is_empty());
        let vocab = badge(&badges, "vocab");
        assert_eq!((vocab.level, vocab.is_new), (1, false));
    }

    #[test]
    fn time_counts_hours() {
        let input = GrowthInput {
            time: vec![
                ("2026-11-01".into(), HOUR),
                ("2026-11-02".into(), HOUR / 2),
                ("2026-11-03".into(), HOUR / 2),
            ],
            ..Default::default()
        };
        let (badges, fresh) = evaluate(&series(&input, &[]), &HashMap::new());
        assert_eq!(badge(&badges, "time").level, 1);
        assert_eq!(fresh, vec![("time_1".into(), "2026-11-03".into())]);
    }

    #[tokio::test]
    async fn overview_records_new_levels_until_seen() {
        let pool = crate::test_support::memory_pool().await;
        let service = BadgeService::new(pool.clone());
        let first = service.overview().await.unwrap();
        assert_eq!(first.total, 35);
        assert_eq!(first.earned, 0);

        let fx = crate::test_support::seed_schedule(&pool, 1).await;
        // 20 句不同的跟读读得好，再加同一句同一天重复读、一句分数不够
        for i in 0..22 {
            let (text, score) = match i {
                20 => ("sentence 0".to_string(), 95),
                21 => ("low".to_string(), 60),
                _ => (format!("sentence {i}"), 85),
            };
            sqlx::query("INSERT INTO pronunciation_attempts (plan_id, source, text, score, detail, created_at) VALUES (?, 'word', ?, ?, '{}', '2026-11-27T00:00:00.000Z')")
                .bind(fx.plan_id)
                .bind(text)
                .bind(score)
                .execute(pool.as_ref())
                .await
                .unwrap();
        }
        let now = service.overview().await.unwrap();
        let speak = badge(&now.badges, "speak");
        assert_eq!((speak.current, speak.level, speak.is_new), (20, 1, true));
        assert_eq!(now.earned, 1);

        assert_eq!(service.mark_seen(&["speak".into()]).await.unwrap(), 1);
        let after = service.overview().await.unwrap();
        assert!(!badge(&after.badges, "speak").is_new);
    }

    #[tokio::test]
    async fn dialogue_badge_counts_real_practice_once_per_material_and_day() {
        let pool = crate::test_support::memory_pool().await;
        let used = r#"[{"word":"zoo","form":"zoo","sentence":"I went to the zoo.","at":"x"}]"#;
        // (id, 素材, 句数, 用上的词, 开始时刻)
        let rows = [
            ("a", 1, 6, used, "2026-11-27T02:00:00.000Z"),
            ("b", 1, 8, used, "2026-11-27T03:00:00.000Z"), // 同一份素材同一天：不重复算
            ("c", 2, 3, used, "2026-11-27T04:00:00.000Z"), // 只说了 3 句：不算
            ("d", 3, 9, "[]", "2026-11-27T05:00:00.000Z"), // 没用上练习词汇：不算
            ("e", 1, 5, used, "2026-11-28T02:00:00.000Z"), // 第二天又练：算
        ];
        for (id, ref_id, sentences, uses, at) in rows {
            sqlx::query("INSERT INTO dialogue_sessions (id, kind, ref_id, title, uses, sentences, started_at, updated_at) VALUES (?, 'passage', ?, 't', ?, ?, ?, ?)")
                .bind(id)
                .bind(ref_id)
                .bind(uses)
                .bind(sentences)
                .bind(at)
                .bind(at)
                .execute(pool.as_ref())
                .await
                .unwrap();
        }
        let now = BadgeService::new(pool.clone()).overview().await.unwrap();
        let dialogue = badge(&now.badges, "dialogue");
        assert_eq!((dialogue.current, dialogue.level), (2, 1));
    }
}
