//! 学习计划里的短文（C4，DECISIONS D29）：
//! - 计划的练习内容：words 只练单词 / passages 只练短文 / both 两者都练；
//! - 短文任务 = 短文库里的一篇短文 + 一套题组（为空：只朗读、自由学习，点「读完了」算完成）+ 阅读 / 听力 / 词汇理解；
//! - 一篇短文可以排几项练习（不同的题组，如先阅读理解、后词汇理解，D68）；只朗读的短文只有这一项；
//! - 任务按顺序从计划开始日起每 N 天一项；完成后日期、题组、方式锁定；到期没完成的留在今日任务里；
//! - 计划结束日 = 单词结束日与最后一篇短文日期中较晚的（只练短文 = 最后一篇短文的日期）；
//! - 计划自动完成：单词全部掌握（没有单词视为满足）且短文全部完成。
//!
//! 计划自身不产生短文：短文都来自短文库。

use crate::error::{AppError, AppResult};
use crate::logger::Logger;
use crate::repositories::passage_repository::PassageRepository;
use crate::repositories::plan_passage_repository::{PlanPassageRepository as Repo, PlanPassageRow};
use crate::repositories::study_plan_repository::{StatusChange, StudyPlanRepository};
use crate::types::common::Id;
use crate::types::passage::{
    PlanPassage, PlanPassageCandidate, PlanPassageCandidatesRequest, PlanPassageInput,
    SetPlanPassagesRequest, TodayPassageTask,
};
use chrono::{Duration, NaiveDate};
use sqlx::{SqliteConnection, SqlitePool};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub const PRACTICE_CONTENTS: [&str; 3] = ["words", "passages", "both"];
pub const DEFAULT_INTERVAL_DAYS: i64 = 2;
pub const INTERVAL_RANGE: std::ops::RangeInclusive<i64> = 1..=30;
/// 一个计划最多放多少篇短文
pub const MAX_PLAN_PASSAGES: usize = 60;
/// 一个计划最多多少项短文练习（一篇短文可以排几项）
pub const MAX_PLAN_TASKS: usize = 120;
const PLAN_MODES: [&str; 3] = ["reading", "listening", "vocab"];
/** 做题的方式（等待出题只能是这些） */
const SET_MODES: [&str; 3] = PLAN_MODES;

/// 任务的对应键：短文 + 题组；等待出题的按短文 + 方式（D71）
fn task_key(
    passage_id: Id,
    set_id: Option<Id>,
    pending: bool,
    mode: &str,
) -> (Id, Option<Id>, Option<String>) {
    (passage_id, set_id, pending.then(|| mode.to_string()))
}
/// 可以改短文的计划状态：未结束的计划
const EDITABLE: [&str; 4] = ["Draft", "Pending", "Active", "Paused"];

// ==================== 规则（纯函数） ====================

/// 校验练习内容与间隔天数
pub fn validate_settings(practice_content: &str, interval_days: i64) -> AppResult<()> {
    if !PRACTICE_CONTENTS.contains(&practice_content) {
        return Err(AppError::ValidationError(
            "练习内容只能是单词、短文或两者都练".to_string(),
        ));
    }
    if !INTERVAL_RANGE.contains(&interval_days) {
        return Err(AppError::ValidationError(format!(
            "短文间隔天数需要在 {}–{} 天之间",
            INTERVAL_RANGE.start(),
            INTERVAL_RANGE.end()
        )));
    }
    Ok(())
}

/// 校验短文任务列表的形状：同一篇的同一套题只排一次、只朗读的短文不再排题、方式合法、篇数与项数上限、与练习内容一致
pub fn validate_inputs(practice_content: &str, inputs: &[PlanPassageInput]) -> AppResult<()> {
    if practice_content == "words" && !inputs.is_empty() {
        return Err(AppError::ValidationError(
            "只练单词的计划不能加短文；要加短文请把练习内容改成「两者都练」".to_string(),
        ));
    }
    if practice_content != "words" && inputs.is_empty() {
        return Err(AppError::ValidationError("请至少选一篇短文".to_string()));
    }
    let passages: HashSet<Id> = inputs.iter().map(|i| i.passage_id).collect();
    if passages.len() > MAX_PLAN_PASSAGES {
        return Err(AppError::ValidationError(format!(
            "一个计划最多放 {} 篇短文",
            MAX_PLAN_PASSAGES
        )));
    }
    if inputs.len() > MAX_PLAN_TASKS {
        return Err(AppError::ValidationError(format!(
            "一个计划最多安排 {} 项短文练习",
            MAX_PLAN_TASKS
        )));
    }
    let mut seen = HashSet::new();
    let mut read_only = HashSet::new();
    let mut with_sets = HashSet::new();
    for input in inputs {
        if input.pending && (input.set_id.is_some() || !SET_MODES.contains(&input.mode.as_str())) {
            return Err(AppError::ValidationError(
                "等待出题的练习只能是阅读、听力或词汇理解".to_string(),
            ));
        }
        if !seen.insert(task_key(
            input.passage_id,
            input.set_id,
            input.pending,
            &input.mode,
        )) {
            return Err(AppError::ValidationError(
                "同一篇短文的同一套题只能安排一次".to_string(),
            ));
        }
        let fresh = if input.set_id.is_none() && !input.pending {
            read_only.insert(input.passage_id);
            !with_sets.contains(&input.passage_id)
        } else {
            with_sets.insert(input.passage_id);
            !read_only.contains(&input.passage_id)
        };
        if !fresh {
            return Err(AppError::ValidationError(
                "只朗读的短文不能再安排题组；要做题请去掉「只朗读」".to_string(),
            ));
        }
        if !PLAN_MODES.contains(&input.mode.as_str()) {
            return Err(AppError::ValidationError(
                "练习方式只能是阅读、听力或词汇理解".to_string(),
            ));
        }
    }
    Ok(())
}

/// 排期：每个排期日排 `per_day` 项（D72），第 i 项（从 0 起）自然日期 = 开始日 + ⌊i / per_day⌋ × 间隔。
/// 已完成的（`locked` 为 Some）保留原日期；没完成的取自然日期，但不早于 `floor`（已开始的计划为今天，
/// 避免新加的短文一加进来就逾期）；与前面没完成的同一天排满 `per_day` 项后，下一项至少隔一个间隔。
pub fn schedule_dates(
    start: NaiveDate,
    interval_days: i64,
    per_day: i64,
    locked: &[Option<NaiveDate>],
    floor: Option<NaiveDate>,
) -> Vec<NaiveDate> {
    let interval = Duration::days(interval_days.max(1));
    let per_day = per_day.max(1) as usize;
    // 上一个没完成的日期与那天已排的项数
    let mut cursor: Option<(NaiveDate, usize)> = None;
    locked
        .iter()
        .enumerate()
        .map(|(i, done)| {
            if let Some(date) = done {
                return *date;
            }
            let mut date = start + interval * (i / per_day) as i32;
            if let Some(floor) = floor {
                date = date.max(floor);
            }
            if let Some((prev, n)) = cursor {
                date = if n >= per_day {
                    date.max(prev + interval)
                } else {
                    date.max(prev)
                };
            }
            cursor = Some(match cursor {
                Some((prev, n)) if prev == date => (date, n + 1),
                _ => (date, 1),
            });
            date
        })
        .collect()
}

/// 「几天学完」（D72）→ 做题与朗读的排法：项数不比天数多时一天一项、均匀隔开；比天数多时每天几项。
/// 返回（间隔天数, 每天几项）
pub fn spread(tasks: usize, days: i64) -> (i64, i64) {
    let days = days.max(1);
    if tasks == 0 {
        return (DEFAULT_INTERVAL_DAYS, 1);
    }
    if tasks as i64 <= days {
        (
            (days / tasks as i64).clamp(*INTERVAL_RANGE.start(), *INTERVAL_RANGE.end()),
            1,
        )
    } else {
        (1, ((tasks as i64 + days - 1) / days).min(20))
    }
}

/// 任务状态：completed / due（今天）/ overdue / upcoming
pub fn item_status(scheduled_date: &str, completed: bool, today: &str) -> &'static str {
    if completed {
        "completed"
    } else if scheduled_date < today {
        "overdue"
    } else if scheduled_date == today {
        "due"
    } else {
        "upcoming"
    }
}

// ==================== 事务内的协作函数（计划服务、练习服务、短文服务共用） ====================

/// 校验每项短文存在、题组属于这篇短文
pub async fn check_inputs_exist_conn(
    conn: &mut SqliteConnection,
    inputs: &[PlanPassageInput],
) -> AppResult<()> {
    for input in inputs {
        if !Repo::passage_exists_conn(conn, input.passage_id).await? {
            return Err(AppError::ValidationError(format!(
                "短文 {} 不存在，可能已被删除",
                input.passage_id
            )));
        }
        if let Some(set_id) = input.set_id {
            match Repo::set_passage_conn(conn, set_id).await? {
                Some((passage_id, _)) if passage_id != input.passage_id => {
                    return Err(AppError::ValidationError(
                        "选的题组不属于这篇短文，请重新选择".to_string(),
                    ))
                }
                None => {
                    return Err(AppError::ValidationError(
                        "选的题组已被删除，请重新选择".to_string(),
                    ))
                }
                Some((_, mode)) if mode != input.mode => {
                    return Err(AppError::ValidationError(
                        "题组和练习方式对不上，请重新选择".to_string(),
                    ))
                }
                _ => {}
            }
        }
    }
    Ok(())
}

/// 新建计划时写入练习内容与短文任务（调用方事务内；短文已校验）
pub async fn init_conn(
    conn: &mut SqliteConnection,
    plan_id: Id,
    practice_content: &str,
    interval_days: i64,
    inputs: &[PlanPassageInput],
    today: NaiveDate,
) -> AppResult<()> {
    Repo::update_settings_conn(conn, plan_id, practice_content, interval_days).await?;
    for (i, input) in inputs.iter().enumerate() {
        // 先占位，下面统一排期
        Repo::insert_item_conn(conn, plan_id, input, i as i64, "").await?;
    }
    reschedule_conn(conn, plan_id, today).await
}

/// 按计划开始日与间隔重排没完成的短文日期，并刷新计划结束日。
/// 开始学习、重新学习、暂停后继续、改短文时调用。
pub async fn reschedule_conn(
    conn: &mut SqliteConnection,
    plan_id: Id,
    today: NaiveDate,
) -> AppResult<()> {
    let Some(settings) = Repo::settings_conn(conn, plan_id).await? else {
        return Ok(());
    };
    let items = Repo::items_conn(conn, plan_id).await?;
    if items.is_empty() {
        return Repo::refresh_end_date_conn(conn, plan_id).await;
    }
    let start = settings
        .start_date
        .as_deref()
        .and_then(crate::time::parse_date)
        .unwrap_or(today);
    let started = matches!(settings.unified_status.as_str(), "Active" | "Paused");
    let locked: Vec<Option<NaiveDate>> = items
        .iter()
        .map(|it| {
            it.completed_at
                .as_ref()
                .and_then(|_| crate::time::parse_date(&it.scheduled_date))
        })
        .collect();
    let dates = schedule_dates(
        start,
        settings.interval_days,
        settings.per_day,
        &locked,
        started.then_some(today),
    );
    for (item, date) in items.iter().zip(dates) {
        let date = crate::time::format_date(date);
        if item.scheduled_date != date {
            Repo::update_date_conn(conn, item.id, &date).await?;
        }
    }
    Repo::refresh_end_date_conn(conn, plan_id).await
}

/// 待开始的计划第一次练习（单词或短文）时自动转为进行中：日程平移到从今天开始，短文重新排期
pub async fn auto_start_conn(
    plans: &StudyPlanRepository,
    conn: &mut SqliteConnection,
    plan_id: Id,
    today: NaiveDate,
) -> AppResult<()> {
    if plans
        .find_unified_status_conn(conn, plan_id)
        .await?
        .as_deref()
        != Some("Pending")
    {
        return Ok(());
    }
    plans
        .transition_conn(
            conn,
            plan_id,
            &["Pending"],
            "Active",
            StatusChange {
                set_actual_start: true,
                ..Default::default()
            },
            "开始学习",
            "第一次练习，自动开始学习",
        )
        .await?;
    plans.start_now_conn(conn, plan_id, today).await?;
    reschedule_conn(conn, plan_id, today).await
}

/// 计划自动完成：单词日程全部练过且单词全部掌握（没有单词视为满足），且短文全部完成。
/// 只对待开始 / 进行中的计划生效；返回是否完成了。
pub async fn try_auto_complete_conn(
    plans: &StudyPlanRepository,
    conn: &mut SqliteConnection,
    plan_id: Id,
) -> AppResult<bool> {
    let Some(settings) = Repo::settings_conn(conn, plan_id).await? else {
        return Ok(false);
    };
    if !matches!(settings.unified_status.as_str(), "Active" | "Pending") {
        return Ok(false);
    }
    let words_done = plans
        .count_unpracticed_schedules_conn(conn, plan_id)
        .await?
        == 0
        && crate::services::srs::unmastered_count(conn, plan_id).await? == 0;
    if !words_done || Repo::pending_count_conn(conn, plan_id).await? > 0 {
        return Ok(false);
    }
    let reason = match settings.practice_content.as_str() {
        "passages" => "短文全部完成，自动完成",
        "both" => "全部单词都已掌握、短文全部完成，自动完成",
        _ => "全部单词都已掌握，自动完成",
    };
    plans
        .transition_conn(
            conn,
            plan_id,
            &["Active", "Pending"],
            "Completed",
            StatusChange {
                set_actual_end: true,
                ..Default::default()
            },
            "完成",
            reason,
        )
        .await?;
    Ok(true)
}

/// 计划内的一次短文作答完成：对应的任务（同一篇短文、同一套题、同一种方式）标记完成，再看计划能否自动完成。
/// 计划已暂停 / 结束，或计划里这篇的安排已经变了：作答转为自由练习，不计入计划
pub async fn on_attempt_completed_conn(
    plans: &StudyPlanRepository,
    conn: &mut SqliteConnection,
    plan_id: Id,
    passage_id: Id,
    set_id: Id,
    mode: &str,
    attempt_id: Id,
) -> AppResult<()> {
    let status = plans.find_unified_status_conn(conn, plan_id).await?;
    let item = Repo::find_item_conn(conn, plan_id, passage_id, Some(set_id)).await?;
    let matches = item.as_ref().is_some_and(|it| it.mode == mode);
    // 暂停 / 结束期间不能练习；计划改了这篇的安排：这次作答只算自由练习
    if !matches!(status.as_deref(), Some("Pending" | "Active")) || !matches {
        return Repo::detach_attempt_conn(conn, attempt_id).await;
    }
    let item = item.expect("matches 为真时任务存在");
    if item.completed_at.is_some() {
        return Ok(());
    }
    Repo::mark_completed_conn(conn, item.id, Some(attempt_id)).await?;
    try_auto_complete_conn(plans, conn, plan_id).await?;
    Ok(())
}

/// 计划内的短文作答前校验：计划可以练习、短文在计划里、题组与方式和计划安排的一致
pub async fn check_plan_attempt_conn(
    plans: &StudyPlanRepository,
    conn: &mut SqliteConnection,
    plan_id: Id,
    passage_id: Id,
    set_id: Id,
    mode: &str,
) -> AppResult<()> {
    let status = plans
        .find_unified_status_conn(conn, plan_id)
        .await?
        .ok_or_else(|| AppError::NotFound("学习计划不存在，可能已被删除".to_string()))?;
    if !matches!(status.as_str(), "Pending" | "Active") {
        return Err(AppError::ValidationError(
            "这个学习计划已暂停或已结束，不能练习".to_string(),
        ));
    }
    let item = Repo::find_item_conn(conn, plan_id, passage_id, Some(set_id))
        .await?
        .ok_or_else(|| {
            AppError::ValidationError(
                "计划里没有安排这篇短文的这套题，请从计划里重新进入".to_string(),
            )
        })?;
    if item.mode != mode {
        return Err(AppError::ValidationError(
            "计划里这篇短文安排的题组或练习方式已经变了，请从计划里重新进入".to_string(),
        ));
    }
    Ok(())
}

// ==================== 服务 ====================

pub struct PlanPassageService {
    pool: Arc<SqlitePool>,
    repo: Repo,
    plans: StudyPlanRepository,
    passages: PassageRepository,
    logger: Arc<Logger>,
}

impl PlanPassageService {
    pub fn new(pool: Arc<SqlitePool>, logger: Arc<Logger>) -> Self {
        Self {
            repo: Repo::new(pool.clone()),
            plans: StudyPlanRepository::new(pool.clone(), logger.clone()),
            passages: PassageRepository::new(pool.clone()),
            pool,
            logger,
        }
    }

    /// 计划里的短文任务（按顺序）
    pub async fn get_plan_passages(&self, plan_id: Id) -> AppResult<Vec<PlanPassage>> {
        let today = crate::time::format_date(crate::time::local_today());
        Ok(self
            .repo
            .details(plan_id)
            .await?
            .into_iter()
            .map(|r| PlanPassage {
                is_video: r.is_video,
                word_book_id: r.word_book_id,
                awaiting_set: r.item.awaiting_set,
                read_ms: r.item.read_ms,
                id: r.item.id,
                plan_id: r.plan_id,
                passage_id: r.item.passage_id,
                title: r.title,
                level: r.level,
                word_count: r.word_count,
                set_id: r.item.set_id,
                set_name: r.set_name,
                status: item_status(
                    &r.item.scheduled_date,
                    r.item.completed_at.is_some(),
                    &today,
                )
                .to_string(),
                mode: r.item.mode,
                sort_order: r.item.sort_order,
                scheduled_date: r.item.scheduled_date,
                completed_at: r.item.completed_at,
                attempt: r.attempt,
            })
            .collect())
    }

    /// 修改计划的练习内容与短文：只能增加练习内容或去掉没练过的短文；已完成的短文必须保留（日期、题组、方式锁定）
    pub async fn set_plan_passages(&self, request: &SetPlanPassagesRequest) -> AppResult<()> {
        let content = request.practice_content.as_str();
        if let Some(interval) = request.interval_days {
            validate_settings(content, interval)?;
        }
        validate_inputs(content, &request.passages)?;
        let today = crate::time::local_today();
        let mut tx = crate::services::srs::begin_write(&self.pool).await?;
        let settings = Repo::settings_conn(&mut tx, request.plan_id)
            .await?
            .ok_or_else(|| AppError::NotFound("学习计划不存在，可能已被删除".to_string()))?;
        if !EDITABLE.contains(&settings.unified_status.as_str()) {
            return Err(AppError::ValidationError(
                "计划已结束，不能再调整；可以“重新学习”后再改".to_string(),
            ));
        }
        let has_words = self
            .plans
            .find_plan_words_count_conn(&mut tx, request.plan_id)
            .await?
            > 0;
        if has_words && content == "passages" {
            return Err(AppError::ValidationError(
                "这个计划里有单词，不能改成只练短文；可以选「两者都练」".to_string(),
            ));
        }
        if !has_words && content != "passages" {
            return Err(AppError::ValidationError(
                "这个计划里还没有单词，练习内容只能是短文；要练单词请先追加词汇本".to_string(),
            ));
        }
        check_inputs_exist_conn(&mut tx, &request.passages).await?;

        // 任务按「短文 + 题组」对应：留下的只改顺序，去掉的删除（已完成的不能去掉），新的插入
        let existing = Repo::items_conn(&mut tx, request.plan_id).await?;
        let key_of =
            |it: &PlanPassageRow| task_key(it.passage_id, it.set_id, it.awaiting_set, &it.mode);
        let by_task: HashMap<(Id, Option<Id>, Option<String>), &PlanPassageRow> =
            existing.iter().map(|it| (key_of(it), it)).collect();
        let wanted: HashSet<(Id, Option<Id>, Option<String>)> = request
            .passages
            .iter()
            .map(|p| task_key(p.passage_id, p.set_id, p.pending, &p.mode))
            .collect();
        for item in existing.iter().filter(|it| it.completed_at.is_some()) {
            if !wanted.contains(&key_of(item)) {
                return Err(AppError::ValidationError(
                    "已经完成的练习不能从计划里去掉".to_string(),
                ));
            }
        }
        for item in existing.iter().filter(|it| !wanted.contains(&key_of(it))) {
            Repo::delete_item_conn(&mut tx, item.id).await?;
        }
        for (i, input) in request.passages.iter().enumerate() {
            let order = i as i64;
            match by_task.get(&task_key(
                input.passage_id,
                input.set_id,
                input.pending,
                &input.mode,
            )) {
                Some(item) => Repo::update_sort_order_conn(&mut tx, item.id, order).await?,
                None => {
                    Repo::insert_item_conn(&mut tx, request.plan_id, input, order, "").await?;
                }
            }
        }
        // 有计划天数的（D72 / D77）：没完成的练习按剩下的天数自动分（一天一项隔开，或每天几项）；旧计划按给的间隔
        let open = request
            .passages
            .iter()
            .filter(|p| {
                !by_task
                    .get(&task_key(p.passage_id, p.set_id, p.pending, &p.mode))
                    .is_some_and(|it| it.completed_at.is_some())
            })
            .count();
        // 周期里还剩几天；给了间隔、没记天数，或周期已经过了（旧版本的计划记的是旧口径的天数，常常早就过了）
        // 时为 None：按给的或原来的间隔与每天项数，不把没完成的全挤到今天
        let left = match request.interval_days {
            Some(_) => None,
            None => {
                match crate::repositories::plan_pace_repository::period_conn(
                    &mut tx,
                    request.plan_id,
                )
                .await?
                {
                    Some((_, days, start)) if days > 0 => {
                        let start = start
                            .as_deref()
                            .and_then(crate::time::parse_date)
                            .unwrap_or(today);
                        let left = ((start + chrono::Duration::days(days - 1)) - start.max(today))
                            .num_days()
                            + 1;
                        (left >= 1).then_some(left)
                    }
                    _ => None,
                }
            }
        };
        let (interval, per_day) = match left {
            Some(left) => spread(open, left),
            None => (
                request.interval_days.unwrap_or(settings.interval_days),
                settings.per_day,
            ),
        };
        Repo::update_settings_conn(&mut tx, request.plan_id, content, interval).await?;
        Repo::set_per_day_conn(&mut tx, request.plan_id, per_day).await?;
        reschedule_conn(&mut tx, request.plan_id, today).await?;
        // 去掉了没练的短文后可能已经全部完成
        try_auto_complete_conn(&self.plans, &mut tx, request.plan_id).await?;
        tx.commit().await?;
        Ok(())
    }

    /// 今天的短文任务（到期没完成的 + 今天完成的）
    pub async fn today_tasks(&self) -> AppResult<Vec<TodayPassageTask>> {
        let today = crate::time::format_date(crate::time::local_today());
        Ok(self
            .repo
            .today(&today)
            .await?
            .into_iter()
            .map(|r| TodayPassageTask {
                is_video: r.is_video,
                word_book_id: r.word_book_id,
                awaiting_set: r.item.awaiting_set,
                item_id: r.item.id,
                plan_id: r.plan_id,
                plan_name: r.plan_name,
                passage_id: r.item.passage_id,
                title: r.title,
                word_count: r.word_count,
                set_id: r.item.set_id,
                set_name: r.set_name,
                status: item_status(
                    &r.item.scheduled_date,
                    r.item.completed_at.is_some(),
                    &today,
                )
                .to_string(),
                mode: r.item.mode,
                scheduled_date: r.item.scheduled_date,
            })
            .collect())
    }

    /// 只朗读的任务（没有题组）：读完了算完成
    /// `read_ms`：这次朗读的有效时长（毫秒，前端从打开到「读完了」、不含切走的时间），计入练习时长
    pub async fn complete_reading(
        &self,
        plan_id: Id,
        passage_id: Id,
        read_ms: i64,
    ) -> AppResult<()> {
        let today = crate::time::local_today();
        let mut tx = crate::services::srs::begin_write(&self.pool).await?;
        let status = self
            .plans
            .find_unified_status_conn(&mut tx, plan_id)
            .await?
            .ok_or_else(|| AppError::NotFound("学习计划不存在，可能已被删除".to_string()))?;
        if !matches!(status.as_str(), "Pending" | "Active") {
            return Err(AppError::ValidationError(
                "这个学习计划已暂停或已结束，不能练习".to_string(),
            ));
        }
        let item = Repo::find_item_conn(&mut tx, plan_id, passage_id, None)
            .await?
            .ok_or_else(|| {
                AppError::ValidationError("这篇短文在计划里安排了题组，做完题才算完成".to_string())
            })?;
        if item.completed_at.is_some() {
            return Ok(());
        }
        auto_start_conn(&self.plans, &mut tx, plan_id, today).await?;
        if Repo::mark_completed_conn(&mut tx, item.id, None).await? {
            // 一次朗读最多算 3 小时（页面忘了关时不虚高）
            Repo::set_read_ms_conn(&mut tx, item.id, read_ms.clamp(0, 3 * 3_600_000)).await?;
        }
        try_auto_complete_conn(&self.plans, &mut tx, plan_id).await?;
        tx.commit().await?;
        Ok(())
    }

    /// 可选的全部素材（D69）：正式的、有词的词汇本（带练习载体上的题组）+ 短文与场景片段
    pub async fn material_candidates(
        &self,
        request: &PlanPassageCandidatesRequest,
    ) -> AppResult<crate::types::passage::PlanMaterialCandidates> {
        use crate::repositories::wordbook_repository::{WordBookFilters, WordBookRepository};
        let passages = self.candidates(request).await?;
        let books = WordBookRepository::new(self.pool.clone(), self.logger.clone())
            .find_all(WordBookFilters {
                status: Some("normal".to_string()),
                include_deleted: false,
            })
            .await?;
        let mut sets = self.passages.all_set_summaries().await?;
        let mut word_books = Vec::new();
        for b in books.into_iter().filter(|b| b.total_words > 0) {
            let carrier_id = self.passages.word_book_carrier(b.id).await?;
            word_books.push(crate::types::passage::PlanWordBookCandidate {
                id: b.id,
                title: b.title,
                description: b.description,
                icon: b.icon,
                icon_color: b.icon_color,
                word_count: b.total_words as i64,
                tags: b.tags,
                carrier_id,
                sets: carrier_id
                    .and_then(|id| sets.remove(&id))
                    .unwrap_or_default(),
            });
        }
        Ok(crate::types::passage::PlanMaterialCandidates {
            word_books,
            passages,
        })
    }

    /// 可加进计划的短文与视频片段：按相关度（目标词里属于计划单词 / 所选词汇本的个数）从高到低，同分按新到旧
    pub async fn candidates(
        &self,
        request: &PlanPassageCandidatesRequest,
    ) -> AppResult<Vec<PlanPassageCandidate>> {
        let word_ids: HashSet<Id> = match request.plan_id {
            Some(plan_id) => self.repo.plan_word_ids(plan_id).await?,
            None if !request.book_ids.is_empty() => {
                self.repo.book_word_ids(&request.book_ids).await?
            }
            None => Vec::new(),
        }
        .into_iter()
        .collect();
        let mut sets = self.passages.all_set_summaries().await?;
        let mut out: Vec<PlanPassageCandidate> = self
            .passages
            .list_with_clips()
            .await?
            .into_iter()
            .map(|passage| {
                let overlap = passage
                    .target_words
                    .iter()
                    .filter(|w| w.word_id.is_some_and(|id| word_ids.contains(&id)))
                    .count() as i64;
                let sets = sets.remove(&passage.id).unwrap_or_default();
                // 题组按新到旧排列：最早的一套在最后
                let default_set_id = sets.last().map(|s| s.id);
                PlanPassageCandidate {
                    passage,
                    overlap,
                    sets,
                    default_set_id,
                }
            })
            .collect();
        // list 已按新到旧排列，稳定排序保留同分时的顺序
        out.sort_by_key(|c| std::cmp::Reverse(c.overlap));
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::AgentPaths;
    use crate::repositories::plan_passage_repository::PlanPassageRepository;
    use crate::services::passage::tests::{seed_passage, seed_plain_passage};
    use crate::services::passage::PassageService;
    use crate::services::study_plan::StudyPlanService;
    use crate::test_support::{memory_pool, seed_schedule, test_logger};
    use crate::types::passage::{PassageAnswer, SubmitPassageAttemptRequest};
    use serde_json::json;

    fn input(passage_id: Id, set_id: Option<Id>, mode: &str) -> PlanPassageInput {
        PlanPassageInput {
            passage_id,
            set_id,
            mode: mode.into(),
            pending: false,
        }
    }

    async fn plan_status(pool: &Arc<SqlitePool>, plan_id: Id) -> String {
        sqlx::query_scalar("SELECT unified_status FROM study_plans WHERE id = ?")
            .bind(plan_id)
            .fetch_one(pool.as_ref())
            .await
            .unwrap()
    }

    /// 计划任务的练习方式必须和题组一致：阅读题组不能排成听力任务
    #[tokio::test]
    async fn plan_task_mode_must_match_set_mode() {
        let pool = memory_pool().await;
        let (p1, set1) = seed_passage(&pool).await;
        let plans = StudyPlanService::new(pool.clone(), test_logger());
        let request = |mode: &str| {
            serde_json::from_value(json!({
                "name": "短文计划",
                "description": "",
                "start_date": "2026-01-01",
                "end_date": "2026-01-01",
                "ai_plan_data": "",
                "wordbook_ids": [],
                "status": "active",
                "practice_content": "passages",
                "passages": [{ "passageId": p1, "setId": set1, "mode": mode }],
                "passage_interval_days": 2
            }))
            .unwrap()
        };
        let err = plans
            .create_study_plan_with_schedule(request("listening"))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("对不上"), "{err}");
        assert!(plans
            .create_study_plan_with_schedule(request("reading"))
            .await
            .is_ok());
    }

    /// 只练短文的计划：新建排期 → 第一次作答自动开始并平移 → 做完题、读完只朗读的短文 → 自动完成 → 重新学习
    #[tokio::test]
    async fn passages_only_plan_runs_from_creation_to_completion_and_restart() {
        let pool = memory_pool().await;
        let logger = test_logger();
        let (p1, set1) = seed_passage(&pool).await;
        let p2 = seed_plain_passage(&pool, "A Quiet Morning").await;
        let plans = StudyPlanService::new(pool.clone(), logger.clone());
        let request = serde_json::from_value(json!({
            "name": "短文计划",
            "description": "",
            "start_date": "2026-01-01",
            "end_date": "2026-01-01",
            "ai_plan_data": "",
            "wordbook_ids": [],
            "status": "active",
            "practice_content": "passages",
            "passages": [
                { "passageId": p1, "setId": set1, "mode": "reading" },
                { "passageId": p2 }
            ],
            "passage_interval_days": 3
        }))
        .unwrap();
        let plan_id = plans
            .create_study_plan_with_schedule(request)
            .await
            .unwrap();
        let service = PlanPassageService::new(pool.clone(), logger.clone());
        let items = service.get_plan_passages(plan_id).await.unwrap();
        assert_eq!(
            items
                .iter()
                .map(|i| i.scheduled_date.as_str())
                .collect::<Vec<_>>(),
            ["2026-01-01", "2026-01-04"]
        );
        assert_eq!(items[1].set_id, None);
        assert_eq!(items[1].mode, "reading");
        let plan = plans.get_study_plan(plan_id).await.unwrap();
        assert_eq!(plan.unified_status, "Pending");
        assert_eq!(plan.practice_content, "passages");
        assert_eq!(plan.end_date.as_deref(), Some("2026-01-04"));
        assert_eq!((plan.total_passages, plan.completed_passages), (2, 0));

        // 方式和计划安排的不一致：拒绝，计划不受影响
        let passages = PassageService::new(pool.clone(), logger.clone());
        assert!(passages
            .start_attempt(set1, "listening", Some(plan_id))
            .await
            .is_err());
        assert_eq!(plan_status(&pool, plan_id).await, "Pending");

        // 第一次作答：计划开始，短文从今天起重新排期
        let today = crate::time::local_today();
        let attempt = passages
            .start_attempt(set1, "reading", Some(plan_id))
            .await
            .unwrap();
        assert_eq!(attempt.plan_id, Some(plan_id));
        assert_eq!(plan_status(&pool, plan_id).await, "Active");
        let items = service.get_plan_passages(plan_id).await.unwrap();
        assert_eq!(items[0].scheduled_date, crate::time::format_date(today));
        assert_eq!(
            items[1].scheduled_date,
            crate::time::format_date(today + Duration::days(3))
        );
        assert_eq!(items[0].status, "due");
        let tasks = service.today_tasks().await.unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!((tasks[0].passage_id, tasks[0].status.as_str()), (p1, "due"));

        // 计划没结束：短文与它的题组都不能删
        assert!(passages.delete(p1).await.is_err());
        assert!(passages.delete_set(set1).await.is_err());

        // 做完题：任务完成并记下这次作答
        let set = passages.get_set(set1).await.unwrap();
        let answers = set
            .questions
            .iter()
            .map(|q| PassageAnswer {
                question_id: q.id,
                value: q.answer.clone().unwrap_or_else(|| "I want to fly.".into()),
            })
            .collect();
        let paths = AgentPaths {
            program: "/nonexistent/redlark-agent".into(),
            root: std::env::temp_dir().join("redlark-plan-passage-test"),
        };
        passages
            .submit_attempt(
                &SubmitPassageAttemptRequest {
                    attempt_id: attempt.id,
                    active_time: 60_000,
                    answers,
                },
                &paths,
            )
            .await
            .unwrap();
        let items = service.get_plan_passages(plan_id).await.unwrap();
        assert_eq!(items[0].status, "completed");
        assert_eq!(items[0].attempt.as_ref().map(|a| a.id), Some(attempt.id));
        assert_eq!(plan_status(&pool, plan_id).await, "Active");
        // 有题组的任务不能直接“读完了”
        assert!(service.complete_reading(plan_id, p1, 0).await.is_err());

        // 读完只朗读的短文：全部完成，计划自动完成；之后可以删短文
        service.complete_reading(plan_id, p2, 44_000).await.unwrap();
        assert_eq!(plan_status(&pool, plan_id).await, "Completed");
        // 朗读的时长记下来、算进练习时长（回归 BUG08）
        let read_ms: i64 = sqlx::query_scalar(
            "SELECT read_ms FROM study_plan_passages WHERE plan_id = ? AND passage_id = ?",
        )
        .bind(plan_id)
        .bind(p2)
        .fetch_one(pool.as_ref())
        .await
        .unwrap();
        assert_eq!(read_ms, 44_000);
        let plan = plans.get_study_plan(plan_id).await.unwrap();
        assert_eq!((plan.total_passages, plan.completed_passages), (2, 2));
        assert!((plan.progress_percentage - 100.0).abs() < 1e-9);

        // 重新学习：任务回到未完成，作答留作自由练习，从今天重新排期
        plans.restart_study_plan(plan_id).await.unwrap();
        let items = service.get_plan_passages(plan_id).await.unwrap();
        assert!(items.iter().all(|i| i.completed_at.is_none()));
        assert_eq!(items[0].scheduled_date, crate::time::format_date(today));
        let detached: Option<Id> =
            sqlx::query_scalar("SELECT plan_id FROM passage_attempts WHERE id = ?")
                .bind(attempt.id)
                .fetch_one(pool.as_ref())
                .await
                .unwrap();
        assert_eq!(detached, None);
        crate::time::assert_instants_canonical(&pool).await;
    }

    /// 单词计划加短文：练习内容规则、已完成短文不能去掉、日历带短文任务、单词没掌握不会自动完成
    #[tokio::test]
    async fn words_plan_adds_passages_and_keeps_completed_ones() {
        let pool = memory_pool().await;
        let logger = test_logger();
        let fixture = seed_schedule(&pool, 2).await;
        let plan_id = fixture.plan_id;
        for word_id in &fixture.word_ids {
            sqlx::query("INSERT INTO study_plan_words (plan_id, word_id) VALUES (?, ?)")
                .bind(plan_id)
                .bind(word_id)
                .execute(pool.as_ref())
                .await
                .unwrap();
        }
        let (p1, set1) = seed_passage(&pool).await;
        let p2 = seed_plain_passage(&pool, "A Quiet Morning").await;
        let service = PlanPassageService::new(pool.clone(), logger.clone());
        let set = |content: &str, passages: Vec<PlanPassageInput>| SetPlanPassagesRequest {
            plan_id,
            practice_content: content.into(),
            passages,
            interval_days: Some(2),
        };
        // 计划里有单词：不能改成只练短文；只练单词时不能带短文
        assert!(service
            .set_plan_passages(&set("passages", vec![input(p1, Some(set1), "reading")]))
            .await
            .is_err());
        assert!(service
            .set_plan_passages(&set("words", vec![input(p1, None, "reading")]))
            .await
            .is_err());
        // 题组不属于这篇短文
        assert!(service
            .set_plan_passages(&set("both", vec![input(p2, Some(set1), "reading")]))
            .await
            .is_err());

        service
            .set_plan_passages(&set(
                "both",
                vec![
                    input(p2, None, "listening"),
                    input(p1, Some(set1), "reading"),
                ],
            ))
            .await
            .unwrap();
        let today = crate::time::local_today();
        let items = service.get_plan_passages(plan_id).await.unwrap();
        assert_eq!(items[0].passage_id, p2);
        assert_eq!(items[0].scheduled_date, crate::time::format_date(today));
        assert_eq!(
            items[1].scheduled_date,
            crate::time::format_date(today + Duration::days(2))
        );
        let plans = StudyPlanService::new(pool.clone(), logger.clone());
        let plan = plans.get_study_plan(plan_id).await.unwrap();
        assert_eq!(plan.practice_content, "both");
        assert_eq!(plan.end_date, Some(items[1].scheduled_date.clone()));

        // 读完第一篇：单词还没学，计划不会自动完成
        service.complete_reading(plan_id, p2, 0).await.unwrap();
        assert_eq!(plan_status(&pool, plan_id).await, "Active");
        // 已完成的短文不能去掉；可以去掉没练的
        assert!(service
            .set_plan_passages(&set("both", vec![input(p1, Some(set1), "reading")]))
            .await
            .is_err());
        service
            .set_plan_passages(&set("both", vec![input(p2, None, "listening")]))
            .await
            .unwrap();
        assert_eq!(service.get_plan_passages(plan_id).await.unwrap().len(), 1);

        // 日历：今天有一项已完成的短文任务
        let calendar = crate::services::calendar::CalendarService::new(
            crate::repositories::calendar_repository::CalendarRepository::new(
                pool.clone(),
                logger.clone(),
            ),
        );
        use chrono::Datelike;
        let month = calendar
            .get_month_data(today.year(), today.month() as i32, true)
            .await
            .unwrap();
        let day = month
            .days
            .iter()
            .find(|d| d.date == crate::time::format_date(today))
            .unwrap();
        assert_eq!((day.passage_tasks, day.passage_completed), (1, 1));
        assert!(day.is_in_plan);
        crate::time::assert_instants_canonical(&pool).await;
    }

    /// 给短文加一套词汇理解题组（一道看词选释义，答案是 A）
    async fn seed_vocab_set(pool: &Arc<SqlitePool>, passage_id: Id) -> Id {
        use crate::repositories::passage_repository::NewQuestionSet;
        use crate::services::passage_rules::{GeneratedQuestionSet, NewQuestion};
        use crate::types::passage::QuestionSetSpec;
        let spec = QuestionSetSpec {
            cloze: 0,
            choice: 0,
            true_false: 0,
            open: 0,
            word_meaning: 1,
            word_context: 0,
            word_synonym: 0,
            word_match: 0,
            word_fill: 0,
            difficulty: "standard".into(),
        };
        let mut tx = pool.begin().await.unwrap();
        let id = PassageRepository::insert_set_conn(
            &mut tx,
            &NewQuestionSet {
                passage_id,
                name: "词汇 1",
                mode: "vocab",
                spec: &spec,
                model_name: None,
                prompt_fingerprint: None,
            },
            &GeneratedQuestionSet {
                questions: vec![NewQuestion {
                    kind: "word_meaning".into(),
                    stem: "Show your passport here.".into(),
                    options: vec![
                        "an official travel document".into(),
                        "a kind of bag".into(),
                        "a plane seat".into(),
                        "a gate number".into(),
                    ],
                    answer: Some("0".into()),
                    explanation: None,
                    reference_answer: None,
                    rubric: vec![],
                    sentence_index: None,
                    word: Some("passport".into()),
                    stem_zh: Some("在这里出示护照。".into()),
                }],
                cloze_distractors: vec![],
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    /// 做一套题并全部答对（开放题随便答）
    async fn finish_attempt(pool: &Arc<SqlitePool>, set_id: Id, mode: &str, plan_id: Id) -> Id {
        let passages = PassageService::new(pool.clone(), test_logger());
        let attempt = passages
            .start_attempt(set_id, mode, Some(plan_id))
            .await
            .unwrap();
        let set = passages.get_set(set_id).await.unwrap();
        passages
            .submit_attempt(
                &SubmitPassageAttemptRequest {
                    attempt_id: attempt.id,
                    active_time: 30_000,
                    answers: set
                        .questions
                        .iter()
                        .map(|q| PassageAnswer {
                            question_id: q.id,
                            value: q.answer.clone().unwrap_or_else(|| "I want to fly.".into()),
                        })
                        .collect(),
                },
                &AgentPaths {
                    program: "/nonexistent/redlark-agent".into(),
                    root: std::env::temp_dir().join("redlark-plan-passage-test"),
                },
            )
            .await
            .unwrap();
        attempt.id
    }

    /// 一篇短文排几项练习（D68）：先阅读、隔一个间隔再做词汇理解；几项都做完这篇才算完成；
    /// 同一套题不能排两次、只朗读不能和题组同时排；已完成的那项不能去掉
    #[tokio::test]
    async fn one_passage_can_have_several_tasks_in_order() {
        let pool = memory_pool().await;
        let logger = test_logger();
        let (p1, reading) = seed_passage(&pool).await;
        let vocab = seed_vocab_set(&pool, p1).await;
        let p2 = seed_plain_passage(&pool, "A Quiet Morning").await;
        let plans = StudyPlanService::new(pool.clone(), logger.clone());
        let today = crate::time::format_date(crate::time::local_today());
        let plan_id = plans
            .create_study_plan_with_schedule(
                serde_json::from_value(json!({
                    "name": "短文计划",
                    "description": "",
                    "start_date": today,
                    "end_date": today,
                    "ai_plan_data": "",
                    "wordbook_ids": [],
                    "status": "active",
                    "practice_content": "passages",
                    "passages": [
                        { "passageId": p1, "setId": reading, "mode": "reading" },
                        { "passageId": p1, "setId": vocab, "mode": "vocab" },
                        { "passageId": p2 }
                    ],
                    "passage_interval_days": 2
                }))
                .unwrap(),
            )
            .await
            .unwrap();
        let service = PlanPassageService::new(pool.clone(), logger.clone());
        let items = service.get_plan_passages(plan_id).await.unwrap();
        let start = crate::time::local_today();
        assert_eq!(
            items
                .iter()
                .map(|i| (i.passage_id, i.set_id, i.scheduled_date.clone()))
                .collect::<Vec<_>>(),
            [
                (p1, Some(reading), crate::time::format_date(start)),
                (
                    p1,
                    Some(vocab),
                    crate::time::format_date(start + Duration::days(2))
                ),
                (
                    p2,
                    None,
                    crate::time::format_date(start + Duration::days(4))
                ),
            ]
        );
        async fn counts(plans: &StudyPlanService, plan_id: Id) -> (i64, i64) {
            let plan = plans.get_study_plan(plan_id).await.unwrap();
            (plan.total_passages, plan.completed_passages)
        }
        assert_eq!(counts(&plans, plan_id).await, (2, 0));

        // 阅读做完：这篇还有词汇理解，不算完成
        finish_attempt(&pool, reading, "reading", plan_id).await;
        assert_eq!(counts(&plans, plan_id).await, (2, 0));
        // 已完成的那项不能去掉；同一套题排两次、只朗读和题组同时排都拒绝
        let set = |passages: Vec<PlanPassageInput>| SetPlanPassagesRequest {
            plan_id,
            practice_content: "passages".into(),
            passages,
            interval_days: Some(2),
        };
        assert!(service
            .set_plan_passages(&set(vec![
                input(p1, Some(vocab), "vocab"),
                input(p2, None, "reading")
            ]))
            .await
            .unwrap_err()
            .to_string()
            .contains("已经完成的练习"));
        assert!(service
            .set_plan_passages(&set(vec![
                input(p1, Some(reading), "reading"),
                input(p1, Some(reading), "reading")
            ]))
            .await
            .is_err());
        assert!(service
            .set_plan_passages(&set(vec![
                input(p1, Some(reading), "reading"),
                input(p1, None, "reading")
            ]))
            .await
            .is_err());
        // 有题组的短文不能「读完了」
        assert!(service.complete_reading(plan_id, p1, 0).await.is_err());

        // 词汇理解做完：这篇完成
        finish_attempt(&pool, vocab, "vocab", plan_id).await;
        assert_eq!(counts(&plans, plan_id).await, (2, 1));
        assert_eq!(plan_status(&pool, plan_id).await, "Active");

        // 调整顺序不影响已完成的任务；再读完第二篇：计划自动完成
        service
            .set_plan_passages(&set(vec![
                input(p2, None, "reading"),
                input(p1, Some(reading), "reading"),
                input(p1, Some(vocab), "vocab"),
            ]))
            .await
            .unwrap();
        let items = service.get_plan_passages(plan_id).await.unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items.iter().filter(|i| i.completed_at.is_some()).count(), 2);
        service.complete_reading(plan_id, p2, 0).await.unwrap();
        assert_eq!(plan_status(&pool, plan_id).await, "Completed");
        assert_eq!(counts(&plans, plan_id).await, (2, 2));
        crate::time::assert_instants_canonical(&pool).await;
    }

    /// 缺题的练习先排上、等题出好自动挂上（D71）：同一篇可以同时等阅读和词汇理解；等题的不当成只朗读；
    /// 不合法的组合拒绝
    #[tokio::test]
    async fn awaiting_tasks_get_their_sets_once_generated() {
        let pool = memory_pool().await;
        let logger = test_logger();
        let p2 = seed_plain_passage(&pool, "A Quiet Morning").await;
        let pending = |mode: &str| PlanPassageInput {
            passage_id: p2,
            set_id: None,
            mode: mode.into(),
            pending: true,
        };
        let plans = StudyPlanService::new(pool.clone(), logger.clone());
        let today = crate::time::format_date(crate::time::local_today());
        let plan_id = plans
            .create_study_plan_with_schedule(
                serde_json::from_value(json!({
                    "name": "等题", "description": "", "start_date": today, "end_date": today,
                    "ai_plan_data": "", "wordbook_ids": [], "status": "active", "practice_content": "passages",
                    "passages": [
                        { "passageId": p2, "mode": "reading", "pending": true },
                        { "passageId": p2, "mode": "vocab", "pending": true }
                    ],
                    "passage_interval_days": 2
                }))
                .unwrap(),
            )
            .await
            .unwrap();
        let service = PlanPassageService::new(pool.clone(), logger.clone());
        let items = service.get_plan_passages(plan_id).await.unwrap();
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|i| i.awaiting_set && i.set_id.is_none()));
        // 等题的任务不能当成只朗读去完成
        assert!(service.complete_reading(plan_id, p2, 0).await.is_err());
        assert_eq!(
            PlanPassageRepository::new(pool.clone())
                .awaiting(plan_id)
                .await
                .unwrap(),
            vec![(p2, "reading".to_string()), (p2, "vocab".to_string())]
        );

        // 出好一套阅读题：挂到等阅读题的任务上，词汇理解还在等
        let mut tx = pool.begin().await.unwrap();
        let set_id = PassageRepository::insert_set_conn(
            &mut tx,
            &crate::repositories::passage_repository::NewQuestionSet {
                passage_id: p2,
                name: "第 1 套",
                mode: "reading",
                spec: &crate::services::passage_rules::default_spec("reading", "a2", "auto", 0),
                model_name: None,
                prompt_fingerprint: None,
            },
            &crate::services::passage_rules::GeneratedQuestionSet {
                questions: vec![],
                cloze_distractors: vec![],
            },
        )
        .await
        .unwrap();
        PlanPassageRepository::attach_set_conn(&mut tx, p2, "reading", set_id)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let items = service.get_plan_passages(plan_id).await.unwrap();
        let reading = items.iter().find(|i| i.mode == "reading").unwrap();
        assert_eq!(
            (reading.set_id, reading.awaiting_set),
            (Some(set_id), false)
        );
        assert!(
            items
                .iter()
                .find(|i| i.mode == "vocab")
                .unwrap()
                .awaiting_set
        );

        // 保存时按「短文 + 方式」认出等题的任务，不重复插入
        service
            .set_plan_passages(&SetPlanPassagesRequest {
                plan_id,
                practice_content: "passages".into(),
                passages: vec![input(p2, Some(set_id), "reading"), pending("vocab")],
                interval_days: Some(2),
            })
            .await
            .unwrap();
        assert_eq!(service.get_plan_passages(plan_id).await.unwrap().len(), 2);
        // 等题的不能带题组、不能和只朗读同时排
        let mut bad = pending("vocab");
        bad.set_id = Some(set_id);
        assert!(validate_inputs("passages", &[bad]).is_err());
        assert!(validate_inputs(
            "passages",
            &[pending("reading"), input(p2, None, "reading")]
        )
        .is_err());
        assert!(validate_inputs("passages", &[pending("reading"), pending("vocab")]).is_ok());
    }

    /// 结束日随短文增删重新计算（不只增不减）；暂停期间提交的作答不计入计划
    #[tokio::test]
    async fn end_date_follows_passages_and_paused_submissions_become_free_practice() {
        let pool = memory_pool().await;
        let logger = test_logger();
        let fixture = seed_schedule(&pool, 1).await;
        let plan_id = fixture.plan_id;
        sqlx::query("INSERT INTO study_plan_words (plan_id, word_id) VALUES (?, ?)")
            .bind(plan_id)
            .bind(fixture.word_ids[0])
            .execute(pool.as_ref())
            .await
            .unwrap();
        // 单词：最后一个新词日 10-06 → 单词结束日 10-17（+ 11 天巩固）
        sqlx::query("UPDATE study_plan_schedules SET new_words_count = 1 WHERE id = ?")
            .bind(fixture.schedule_id)
            .execute(pool.as_ref())
            .await
            .unwrap();
        sqlx::query("UPDATE study_plans SET start_date = '2026-10-06', unified_status = 'Pending' WHERE id = ?")
            .bind(plan_id)
            .execute(pool.as_ref())
            .await
            .unwrap();
        let (p1, set1) = seed_passage(&pool).await;
        let p2 = seed_plain_passage(&pool, "Later").await;
        let service = PlanPassageService::new(pool.clone(), logger.clone());
        let set = |passages: Vec<PlanPassageInput>, interval: i64| SetPlanPassagesRequest {
            plan_id,
            practice_content: "both".into(),
            passages,
            interval_days: Some(interval),
        };
        let end = |pool: Arc<SqlitePool>| async move {
            sqlx::query_scalar::<_, Option<String>>("SELECT end_date FROM study_plans WHERE id = ?")
                .bind(plan_id)
                .fetch_one(pool.as_ref())
                .await
                .unwrap()
        };
        // 两篇、间隔 30 天：第二篇 11-05，晚于单词结束日
        service
            .set_plan_passages(&set(
                vec![input(p1, Some(set1), "reading"), input(p2, None, "reading")],
                30,
            ))
            .await
            .unwrap();
        assert_eq!(end(pool.clone()).await.as_deref(), Some("2026-11-05"));
        // 去掉第二篇：结束日回到单词结束日
        service
            .set_plan_passages(&set(vec![input(p1, Some(set1), "reading")], 30))
            .await
            .unwrap();
        assert_eq!(end(pool.clone()).await.as_deref(), Some("2026-10-17"));

        // 开始作答后计划被暂停：提交的作答转为自由练习，任务不完成
        let passages = PassageService::new(pool.clone(), logger.clone());
        let attempt = passages
            .start_attempt(set1, "reading", Some(plan_id))
            .await
            .unwrap();
        sqlx::query("UPDATE study_plans SET unified_status = 'Paused' WHERE id = ?")
            .bind(plan_id)
            .execute(pool.as_ref())
            .await
            .unwrap();
        let qs = passages.get_set(set1).await.unwrap();
        let done = passages
            .submit_attempt(
                &SubmitPassageAttemptRequest {
                    attempt_id: attempt.id,
                    active_time: 1_000,
                    answers: qs
                        .questions
                        .iter()
                        .map(|q| PassageAnswer {
                            question_id: q.id,
                            value: q.answer.clone().unwrap_or_else(|| "I want to fly.".into()),
                        })
                        .collect(),
                },
                &AgentPaths {
                    program: "/nonexistent/redlark-agent".into(),
                    root: std::env::temp_dir().join("redlark-plan-passage-test"),
                },
            )
            .await
            .unwrap();
        assert_eq!(done.plan_id, None);
        assert!(service.get_plan_passages(plan_id).await.unwrap()[0]
            .completed_at
            .is_none());
    }

    /// 候选短文按与所选词汇本的相关度排序，默认题组是最早的一套
    #[tokio::test]
    async fn candidates_rank_by_overlap_with_books() {
        let pool = memory_pool().await;
        let (p1, set1) = seed_passage(&pool).await;
        let p2 = seed_plain_passage(&pool, "Later").await;
        let service = PlanPassageService::new(pool.clone(), test_logger());
        let out = service
            .candidates(&PlanPassageCandidatesRequest {
                book_ids: vec![970],
                plan_id: None,
            })
            .await
            .unwrap();
        assert_eq!(
            out.iter()
                .map(|c| (c.passage.id, c.overlap))
                .collect::<Vec<_>>(),
            [(p1, 2), (p2, 0)]
        );
        assert_eq!(out[0].default_set_id, Some(set1));
        assert_eq!(out[1].default_set_id, None);
    }

    /// 计划候选同时列短文与视频片段；短文库列表仍只列短文
    #[tokio::test]
    async fn candidates_include_video_clips_but_passage_list_does_not() {
        let pool = memory_pool().await;
        let text = seed_plain_passage(&pool, "Text").await;
        let clip = seed_plain_passage(&pool, "Clip").await;
        let now = "2026-10-10T00:00:00.000Z";
        let video_id: Id = sqlx::query_scalar(
            "INSERT INTO videos (title, source_name, created_at, updated_at) VALUES ('v', 'v.mp4', ?1, ?1) RETURNING id",
        )
        .bind(now)
        .fetch_one(pool.as_ref())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO video_clips (video_id, passage_id, seq, start_ms, end_ms, file, created_at)
             VALUES (?, ?, 1, 0, 5000, 'c.mp4', ?)",
        )
        .bind(video_id)
        .bind(clip)
        .bind(now)
        .execute(pool.as_ref())
        .await
        .unwrap();
        let service = PlanPassageService::new(pool.clone(), test_logger());
        let out = service
            .candidates(&PlanPassageCandidatesRequest {
                book_ids: vec![],
                plan_id: None,
            })
            .await
            .unwrap();
        let mut ids: Vec<(Id, String)> = out
            .iter()
            .map(|c| (c.passage.id, c.passage.origin.clone()))
            .collect();
        ids.sort();
        assert_eq!(ids.len(), 2);
        assert!(ids.iter().any(|(id, o)| *id == clip && o == "video"));
        assert!(ids.iter().any(|(id, o)| *id == text && o != "video"));
        let library = PassageRepository::new(pool.clone())
            .list(None, None, None)
            .await
            .unwrap();
        assert_eq!(library.iter().map(|p| p.id).collect::<Vec<_>>(), [text]);
    }

    fn d(s: &str) -> NaiveDate {
        crate::time::parse_date(s).unwrap()
    }

    #[test]
    fn dates_follow_interval_from_start() {
        let dates = schedule_dates(d("2026-10-01"), 2, 1, &[None, None, None], None);
        assert_eq!(
            dates,
            vec![d("2026-10-01"), d("2026-10-03"), d("2026-10-05")]
        );
    }

    #[test]
    fn completed_items_keep_dates_and_pending_ones_start_no_earlier_than_floor() {
        // 第 1 篇 10-02 已完成；今天 10-08：没完成的从今天起每 3 天一篇
        let locked = [Some(d("2026-10-02")), None, None];
        let dates = schedule_dates(d("2026-10-01"), 3, 1, &locked, Some(d("2026-10-08")));
        assert_eq!(
            dates,
            vec![d("2026-10-02"), d("2026-10-08"), d("2026-10-11")]
        );
        // 自然日期已经在今天之后的保持不变
        let dates = schedule_dates(
            d("2026-10-01"),
            3,
            1,
            &[None, None, None],
            Some(d("2026-10-02")),
        );
        assert_eq!(
            dates,
            vec![d("2026-10-02"), d("2026-10-05"), d("2026-10-08")]
        );
    }

    #[test]
    fn inputs_must_match_practice_content() {
        let input = |id: Id| PlanPassageInput {
            passage_id: id,
            set_id: None,
            mode: "reading".into(),
            pending: false,
        };
        assert!(validate_inputs("words", &[]).is_ok());
        assert!(validate_inputs("words", &[input(1)]).is_err());
        assert!(validate_inputs("passages", &[]).is_err());
        assert!(validate_inputs("both", &[input(1), input(2)]).is_ok());
        assert!(validate_inputs("both", &[input(1), input(1)]).is_err());
        // 同一篇可以排几套不同的题，但不能和只朗读同时排
        let with_set = |id: Id, set: Id| PlanPassageInput {
            passage_id: id,
            set_id: Some(set),
            mode: "reading".into(),
            pending: false,
        };
        assert!(validate_inputs("both", &[with_set(1, 10), with_set(1, 11)]).is_ok());
        assert!(validate_inputs("both", &[with_set(1, 10), with_set(1, 10)]).is_err());
        assert!(validate_inputs("both", &[with_set(1, 10), input(1)]).is_err());
        let mut bad = input(3);
        bad.mode = "speaking".into();
        assert!(validate_inputs("passages", &[bad]).is_err());
        assert!(validate_settings("all", 2).is_err());
        assert!(validate_settings("both", 0).is_err());
        assert!(validate_settings("both", 30).is_ok());
    }

    #[test]
    fn several_tasks_a_day_and_spreading_by_days() {
        // 每天 2 项：两项一天，之后隔一个间隔
        let dates = schedule_dates(d("2026-10-01"), 1, 2, &[None, None, None, None, None], None);
        assert_eq!(
            dates,
            vec![
                d("2026-10-01"),
                d("2026-10-01"),
                d("2026-10-02"),
                d("2026-10-02"),
                d("2026-10-03")
            ]
        );
        // 第一项已完成：没完成的从今天起，同一天排满两项再往后
        let locked = [Some(d("2026-10-01")), None, None, None];
        let dates = schedule_dates(d("2026-10-01"), 1, 2, &locked, Some(d("2026-10-05")));
        assert_eq!(
            dates,
            vec![
                d("2026-10-01"),
                d("2026-10-05"),
                d("2026-10-05"),
                d("2026-10-06")
            ]
        );
        // 几天学完 → 排法：项少时隔开，项多时每天几项
        assert_eq!(spread(2, 14), (7, 1));
        assert_eq!(spread(3, 3), (1, 1));
        assert_eq!(spread(5, 2), (1, 3));
        assert_eq!(spread(1, 60), (30, 1));
        assert_eq!(spread(0, 7), (DEFAULT_INTERVAL_DAYS, 1));
    }

    #[test]
    fn item_status_by_date() {
        assert_eq!(item_status("2026-10-05", true, "2026-10-07"), "completed");
        assert_eq!(item_status("2026-10-05", false, "2026-10-07"), "overdue");
        assert_eq!(item_status("2026-10-07", false, "2026-10-07"), "due");
        assert_eq!(item_status("2026-10-09", false, "2026-10-07"), "upcoming");
    }
}
