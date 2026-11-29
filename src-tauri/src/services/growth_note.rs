//! 首页的「AI 老师的观察」（D89）：程序把学习记录整理成事实（都是真实数字），AI 老师从里面挑一件夸、再给一个小提点，
//! 两三句话。数字只能出自事实（`tasks::growth_note` 核对，对不上交回去重写一次）。
//!
//! 不是每次打开首页都写：结果存在 app_settings（`growth.note`），学习记录有变化、并且离上次写超过几个小时
//! （或者换了一天）才重写；很多天没学时也重写，好欢迎他回来。没配 AI 或写失败时，界面沿用规则算的「进步之星」。

use crate::agent::{tasks, AgentPaths};
use crate::error::AppResult;
use crate::logger::Logger;
use crate::repositories::settings_repository::SettingsRepository;
use crate::repositories::tutor_repository::{trouble_words, TroubleWordRow};
use crate::services::agent_settings::{AgentSettingsService, AgentTaskKind};
use crate::services::badges::{BadgeService, LEVELS};
use crate::services::growth::{self, GrowthService, GOAL_DAYS_PER_WEEK};
use crate::services::prompt_profile::PromptProfileService;
use crate::types::{Badge, BadgeOverview, GrowthNote, GrowthNoteState, LearningGrowth};
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use std::sync::Arc;

const SETTING_KEY: &str = "growth.note";
/// 学习记录有变化后，至少隔多久才重写（同一天内）
const REWRITE_AFTER_HOURS: i64 = 6;
/// 学习记录没变化，但隔了这么多天也重写（欢迎回来）
const REWRITE_IDLE_DAYS: i64 = 3;
const LEVEL_NAMES: [&str; LEVELS] = ["青铜", "白银", "黄金", "铂金", "钻石"];

/// 存下来的观察
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Saved {
    text: String,
    generated_at: String,
    /// 写的时候学习记录的样子（变了才需要重写）
    basis: String,
    model_name: Option<String>,
}

/// 学习记录的样子：认识的词、学习时长、读完的篇数、点亮的星
fn basis_of(g: &LearningGrowth, b: &BadgeOverview) -> String {
    format!(
        "{}|{}|{}|{}",
        g.known, g.total_active_ms, g.passages_read, b.earned
    )
}

/// 学习记录比写的时候少了（初始化了数据、或者旧版本删记录时倒退过）：存着的话里的数字已经不对，马上重写
fn basis_shrank(saved: &str, now: &str) -> bool {
    let parse = |s: &str| -> Vec<i64> { s.split('|').filter_map(|x| x.parse().ok()).collect() };
    let (old, new) = (parse(saved), parse(now));
    old.len() == new.len() && old.iter().zip(&new).any(|(o, n)| n < o)
}

/// 要不要重写（纯函数）：没写过；学习记录比写的时候少了；学习记录变了，并且隔了几个小时或换了一天；或者很多天没重写
pub fn needs_rewrite(saved: Option<(&str, &str)>, basis: &str, now: &str) -> bool {
    let Some((generated_at, saved_basis)) = saved else {
        return true;
    };
    if basis_shrank(saved_basis, basis) {
        return true;
    }
    let (Some(at), Some(now_at)) = (
        crate::time::parse_instant(generated_at),
        crate::time::parse_instant(now),
    ) else {
        return true;
    };
    let local = crate::time::local_date_of;
    let age = now_at - at;
    if age >= chrono::Duration::days(REWRITE_IDLE_DAYS) {
        return true;
    }
    saved_basis != basis
        && (age >= chrono::Duration::hours(REWRITE_AFTER_HOURS)
            || local(generated_at) != local(now))
}

fn minutes_text(ms: i64) -> String {
    let minutes = ms / 60_000;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{} 分钟", m),
        (h, 0) => format!("{} 小时", h),
        (h, m) => format!("{} 小时 {} 分钟", h, m),
    }
}

const WEEKDAYS: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];

/// 一枚徽章的现状：「阅读：青铜；现在 4 篇，还差 6 篇 升白银」（满级的写满级）
fn badge_line(b: &Badge) -> String {
    let level = match b.level {
        0 => "还没点亮".to_string(),
        l => LEVEL_NAMES[(l as usize).min(LEVELS) - 1].to_string(),
    };
    match b.targets.get(b.level as usize) {
        None => format!("{}：{}（满级）", b.name, level),
        Some(next) => {
            let left = (next - b.current).max(0);
            let left = if b.id == "time" {
                minutes_text(((left + 59_999) / 60_000) * 60_000)
            } else {
                format!("{} {}", left, b.unit)
            };
            let current = if b.id == "time" {
                minutes_text(b.current)
            } else {
                format!("{} {}", b.current, b.unit)
            };
            format!(
                "{}：{}；现在 {}，还差 {} 升{}",
                b.name, level, current, left, LEVEL_NAMES[b.level as usize]
            )
        }
    }
}

/// 到下一级的进度（0–1）
fn closeness(b: &Badge) -> f64 {
    let Some(next) = b.targets.get(b.level as usize) else {
        return -1.0;
    };
    let from = if b.level > 0 {
        b.targets[b.level as usize - 1]
    } else {
        0
    };
    // 到过的级一直算数，现在的数可能比这一级的门槛还少（旧版本删记录时倒退过）：按 0 算
    ((b.current - from) as f64 / (next - from).max(1) as f64).max(0.0)
}

/// 整理给 AI 老师看的事实（纯函数）
pub fn facts(
    g: &LearningGrowth,
    badges: &BadgeOverview,
    trouble: &[TroubleWordRow],
    last_study: Option<NaiveDate>,
    today: NaiveDate,
) -> String {
    let mut out = vec![format!(
        "今天：{}（{}）",
        crate::time::format_date(today),
        WEEKDAYS[today.weekday().num_days_from_monday() as usize]
    )];
    out.push(match last_study {
        None => "还没有学过".to_string(),
        Some(d) if d == today => "最近一次学习：今天".to_string(),
        Some(d) => format!("最近一次学习：{} 天前", (today - d).num_days()),
    });
    let next = g
        .milestones
        .iter()
        .find(|m| m.reached_date.is_none())
        .map(|m| format!("；下一站 {} 个，还差 {} 个", m.count, m.count - g.known))
        .unwrap_or_default();
    out.push(format!(
        "认识的英语单词：{} 个（这周新认识 {} 个，上周 {} 个）{}",
        g.known, g.known_this_week, g.known_last_week, next
    ));
    let week_ms = |i: usize| {
        g.weeks
            .iter()
            .rev()
            .nth(i)
            .map(|w| w.active_ms_new)
            .unwrap_or(0)
    };
    out.push(format!(
        "学习时长：这周 {}，上周 {}；一共 {}，学过 {} 天",
        minutes_text(week_ms(0)),
        minutes_text(week_ms(1)),
        minutes_text(g.total_active_ms),
        g.study_days
    ));
    let goal_days = g.week_goal_dates.len();
    out.push(if goal_days >= GOAL_DAYS_PER_WEEK {
        format!(
            "本周目标（一周 {} 天、每天学满 10 分钟）：这周已经达标；一共达标 {} 周",
            GOAL_DAYS_PER_WEEK, g.goal_weeks
        )
    } else {
        format!(
            "本周目标（一周 {} 天、每天学满 10 分钟）：这周学满了 {} 天，还差 {} 天；一共达标 {} 周",
            GOAL_DAYS_PER_WEEK,
            goal_days,
            GOAL_DAYS_PER_WEEK - goal_days,
            g.goal_weeks
        )
    });
    if g.streak_days > 1 {
        out.push(format!("连续学习：{} 天", g.streak_days));
    }
    if g.passages_read > 0 {
        out.push(format!(
            "读完或听完的短文：{} 篇，读过 {} 个英文单词",
            g.passages_read, g.words_read
        ));
    }
    let progress: Vec<String> = g
        .highlights
        .iter()
        .filter_map(|h| match (h.kind.as_str(), h.from_percent, h.to_percent) {
            ("set_improved", Some(from), Some(to)) => Some(format!(
                "- 《{}》的{}题：第一次 {} 分，最近一次 {} 分",
                h.title,
                mode_name(h.mode.as_deref()),
                from.round(),
                to.round()
            )),
            ("corrected_words", _, _) => h
                .count
                .map(|n| format!("- 以前拼写写错过、现在会写的词：{} 个", n)),
            _ => None,
        })
        .collect();
    if !progress.is_empty() {
        out.push(format!("最近的进步：\n{}", progress.join("\n")));
    }
    let mut list: Vec<&Badge> = badges.badges.iter().collect();
    list.sort_by(|a, b| closeness(b).total_cmp(&closeness(a)));
    out.push(format!(
        "徽章（{} 枚，各 {} 级：青铜、白银、黄金、铂金、钻石；离下一级近的在前）：\n{}",
        badges.badges.len(),
        LEVELS,
        list.iter()
            .map(|b| format!("- {}", badge_line(b)))
            .collect::<Vec<_>>()
            .join("\n")
    ));
    if !trouble.is_empty() {
        out.push(format!(
            "最近两周容易错的词：{}",
            trouble
                .iter()
                .map(|t| format!("{}（{}，错 {} 次）", t.word, t.meaning, t.wrong))
                .collect::<Vec<_>>()
                .join("、")
        ));
    }
    out.join("\n")
}

fn mode_name(mode: Option<&str>) -> &'static str {
    match mode {
        Some("listening") => "听力",
        Some("vocab") => "词汇理解",
        _ => "阅读",
    }
}

/// 同一时间只写一份（首页开两次、StrictMode 都只写一次）
static WRITING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// 上一次没写成的时刻（UTC）：之后一段时间内不再自动重写，免得每次打开首页都去调 AI（点「换一换」不受限）。
/// 只放内存：重启后可以再试一次
static LAST_FAILURE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
/// 没写成后多久内不自动重试
const RETRY_AFTER_MINUTES: i64 = 30;

/// 刚刚没写成（纯函数）
pub fn failed_recently(last_failure: Option<&str>, now: &str) -> bool {
    match (
        last_failure.and_then(crate::time::parse_instant),
        crate::time::parse_instant(now),
    ) {
        (Some(at), Some(now)) => now - at < chrono::Duration::minutes(RETRY_AFTER_MINUTES),
        _ => false,
    }
}

fn last_failure() -> Option<String> {
    LAST_FAILURE.lock().ok().and_then(|g| g.clone())
}

fn set_last_failure(at: Option<String>) {
    if let Ok(mut g) = LAST_FAILURE.lock() {
        *g = at;
    }
}

pub struct GrowthNoteService {
    pool: Arc<SqlitePool>,
    logger: Arc<Logger>,
}

impl GrowthNoteService {
    pub fn new(pool: Arc<SqlitePool>, logger: Arc<Logger>) -> Self {
        Self { pool, logger }
    }

    async fn saved(&self) -> Option<Saved> {
        let raw = SettingsRepository::get(&self.pool, SETTING_KEY)
            .await
            .ok()??;
        serde_json::from_str(&raw).ok()
    }

    async fn growth(&self) -> AppResult<(LearningGrowth, BadgeOverview, Option<NaiveDate>)> {
        let service = GrowthService::new(self.pool.clone());
        let input = service.input().await?;
        let today = crate::time::local_today();
        let g = growth::build(&input, today);
        let last = input
            .time
            .iter()
            .filter_map(|(d, _)| crate::time::parse_date(d))
            .max();
        // 徽章用同一份汇总数据（不再各读一遍）
        let b = BadgeService::new(self.pool.clone())
            .overview_with(&input)
            .await?;
        Ok((g, b, last))
    }

    async fn teacher_name(&self) -> String {
        PromptProfileService::load(&self.pool)
            .await
            .map(|p| p.tutor_name.trim().to_string())
            .unwrap_or_default()
    }

    /// 现在的观察，以及要不要重写、有没有能用的模型
    pub async fn state(&self) -> AppResult<GrowthNoteState> {
        let saved = self.saved().await;
        let (g, b, _) = self.growth().await?;
        let now = crate::time::now_utc();
        // 刚刚没写成：先不自动重写（界面沿用存着的话或规则算的进步之星）
        let stale = !failed_recently(last_failure().as_deref(), &now)
            && needs_rewrite(
                saved
                    .as_ref()
                    .map(|s| (s.generated_at.as_str(), s.basis.as_str())),
                &basis_of(&g, &b),
                &now,
            );
        let available = AgentSettingsService::new(self.pool.clone(), self.logger.clone())
            .model_for(AgentTaskKind::Chat, None)
            .await
            .is_ok();
        Ok(GrowthNoteState {
            note: saved.map(|s| GrowthNote {
                text: s.text,
                generated_at: s.generated_at,
                model_name: s.model_name,
            }),
            stale,
            available,
            teacher_name: self.teacher_name().await,
        })
    }

    /// 重写（`force` 为界面上点了「换一换」）；不需要重写时直接返回存着的
    pub async fn refresh(&self, paths: &AgentPaths, force: bool) -> AppResult<GrowthNote> {
        let _writing = WRITING.lock().await;
        let saved = self.saved().await;
        let (g, b, last) = self.growth().await?;
        let basis = basis_of(&g, &b);
        let now = crate::time::now_utc();
        if !force {
            let recent_failure = failed_recently(last_failure().as_deref(), &now);
            match &saved {
                Some(s)
                    if recent_failure
                        || !needs_rewrite(Some((&s.generated_at, &s.basis)), &basis, &now) =>
                {
                    return Ok(GrowthNote {
                        text: s.text.clone(),
                        generated_at: s.generated_at.clone(),
                        model_name: s.model_name.clone(),
                    });
                }
                None if recent_failure => {
                    return Err(crate::error::AppError::ExternalServiceError(
                        "老师刚才没写好，稍后再试".to_string(),
                    ));
                }
                _ => {}
            }
        }
        let trouble = trouble_words(&self.pool, &crate::time::days_ago_utc(14), 5).await?;
        let facts = facts(&g, &b, &trouble, last, crate::time::local_today());
        let model = AgentSettingsService::new(self.pool.clone(), self.logger.clone())
            .model_for(AgentTaskKind::Chat, None)
            .await?;
        let profile = PromptProfileService::load(&self.pool).await?;
        let text = match tasks::growth_note(paths, &model, &profile, &facts, &self.logger).await {
            Ok(text) => {
                set_last_failure(None);
                text
            }
            Err(e) => {
                set_last_failure(Some(crate::time::now_utc()));
                return Err(e);
            }
        };
        let note = Saved {
            text,
            generated_at: crate::time::now_utc(),
            basis,
            model_name: Some(model.display_name),
        };
        let mut conn = self.pool.acquire().await?;
        SettingsRepository::set(
            &mut conn,
            SETTING_KEY,
            Some(&serde_json::to_string(&note).unwrap_or_default()),
        )
        .await?;
        Ok(GrowthNote {
            text: note.text,
            generated_at: note.generated_at,
            model_name: note.model_name,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::growth::GrowthInput;

    #[test]
    fn rewrites_only_when_something_new_and_some_time_passed() {
        let now = "2026-11-27T12:00:00.000Z";
        assert!(needs_rewrite(None, "a", now), "没写过");
        // 同一份记录：不重写；隔了 3 天以上：重写（欢迎回来）
        assert!(!needs_rewrite(
            Some(("2026-11-27T11:00:00.000Z", "a")),
            "a",
            now
        ));
        assert!(needs_rewrite(
            Some(("2026-11-24T11:00:00.000Z", "a")),
            "a",
            now
        ));
        // 记录变了，刚写过 1 小时（同一天）：先不重写；隔了 6 小时：重写
        assert!(!needs_rewrite(
            Some(("2026-11-27T11:00:00.000Z", "a")),
            "b",
            now
        ));
        assert!(needs_rewrite(
            Some(("2026-11-27T05:00:00.000Z", "a")),
            "b",
            now
        ));
    }

    /// 学习记录比写的时候少了（初始化了数据）：马上重写，不等几个小时
    #[test]
    fn rewrites_at_once_when_the_record_shrank() {
        let now = "2026-11-27T12:00:00.000Z";
        let saved = Some(("2026-11-27T11:00:00.000Z", "186|3600000|4|3"));
        assert!(needs_rewrite(saved, "0|0|0|0", now));
        assert!(needs_rewrite(saved, "186|3600000|3|3", now));
        // 只多不少、刚写过：照旧等一等
        assert!(!needs_rewrite(saved, "190|3600000|4|3", now));
    }

    /// 没写成后 30 分钟内不自动重试
    #[test]
    fn failed_note_waits_before_retrying() {
        let now = "2026-11-27T12:00:00.000Z";
        assert!(!failed_recently(None, now));
        assert!(failed_recently(Some("2026-11-27T11:50:00.000Z"), now));
        assert!(!failed_recently(Some("2026-11-27T11:00:00.000Z"), now));
    }

    #[test]
    fn facts_carry_the_numbers_the_teacher_may_use() {
        let today = crate::time::parse_date("2026-11-27").unwrap();
        let input = GrowthInput {
            progress: vec![("cat".into(), "2026-11-25".into(), None)],
            time: vec![("2026-11-25".into(), 15 * 60_000)],
            ..Default::default()
        };
        let g = growth::build(&input, today);
        let (badges, _) = crate::services::badges::evaluate(
            &crate::services::badges::series(&input, &[]),
            &Default::default(),
        );
        let b = BadgeOverview {
            earned: 0,
            total: 30,
            badges,
        };
        let trouble = vec![TroubleWordRow {
            word: "habitat".into(),
            meaning: "栖息地".into(),
            book_title: "动物".into(),
            wrong: 3,
            attempts: 4,
        }];
        let text = facts(
            &g,
            &b,
            &trouble,
            crate::time::parse_date("2026-11-25"),
            today,
        );
        assert!(text.contains("今天：2026-11-27（周五）"));
        assert!(text.contains("最近一次学习：2 天前"));
        assert!(text.contains("认识的英语单词：1 个"));
        assert!(text.contains("还差 9 个"));
        assert!(text.contains("这周学满了 1 天，还差 2 天"));
        assert!(text.contains("用功：还没点亮；现在 15 分钟，还差 1 小时 45 分钟 升青铜"));
        assert!(text.contains("habitat（栖息地，错 3 次）"));
        assert!(text.contains(&format!("徽章（{} 枚", b.badges.len())));
        assert!(!text.contains("{{"));
    }
}
