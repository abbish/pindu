//! 练习统计的统一口径（所有统计查询共用，避免各处各算各的）。
//!
//! - 首答：每个（会话, 单词, 步骤）第一条 learn / skip / recognize 记录（skip：一次写对后免做的步骤，算答对；recognize：认读复习，D70）；
//!   纠正后重考（retry）与当轮小测（review）不计入正确率。
//! - 本次通过：某个**已完成**会话中该词首答全对——新词三步、复习词只考第三步——且当轮小测第一次没写错
//!   （与 `StudyScheduleRepository::refresh_completion`、练习结果页一致）。
//!   用于日程完成数、每日学习量等“当天”的统计。
//! - 掌握（长期）：自适应复习的记忆等级 `study_plan_words.srs_box >= SRS_MASTERED_BOX`（间隔 ≥7 天后仍首次写对，见 `services::srs`）。
//!   用于已掌握单词数、计划详情的学习进度。
//! - 已学：`srs_box >= SRS_LEARNED_BOX`（完成过一次含该词的练习），用于学习单词数、首页计划卡进度。
//! - 日期：练习时间以 UTC 的 RFC3339 存储，统计按**本地日期**（`DATE(x, 'localtime')`）分组。
//! - 学习活动（`ACTIVITY_CTE`）：单词拼读 + 计划里的短文（作答 / 只朗读）；学习日、连续学习、时长、热力图都按它。
//! - 时长：有效时长（毫秒，不含暂停）：单词拼读会话 + 短文作答 + 只朗读任务记下的朗读时长。

/// 已完成会话中的首答记录：列 session_id, word_id, step, is_correct, is_review, plan_id, schedule_id, end_time
pub const FIRST_LEARN_CTE: &str = r#"
    first_learn AS (
        SELECT f.session_id, f.word_id, f.step, f.is_correct, COALESCE(sw.is_review, 0) AS is_review,
               ps.plan_id, ps.schedule_id, ps.end_time
        FROM (
            SELECT r.session_id, r.word_id, r.plan_word_id, r.step, r.is_correct,
                   ROW_NUMBER() OVER (PARTITION BY r.session_id, r.word_id, r.step
                                      ORDER BY r.created_at, r.id) AS rn
            FROM word_practice_records r
            WHERE r.kind IN ('learn', 'skip', 'recognize')
        ) f
        JOIN practice_sessions ps ON ps.id = f.session_id
        LEFT JOIN study_plan_schedule_words sw ON sw.id = f.plan_word_id
        WHERE f.rn = 1 AND ps.completed = TRUE
    )"#;

/// 本次通过的（会话, 单词）：首答全对、做满应做的步数（新词 3 步、复习词 1 步），且当轮小测第一次没写错；
/// 列 session_id, word_id, plan_id, end_time。需与 FIRST_LEARN_CTE 一起使用
pub const MASTERED_CTE: &str = r#"
    mastered AS (
        SELECT fl.session_id, fl.word_id, fl.plan_id, fl.end_time
        FROM first_learn fl
        GROUP BY fl.session_id, fl.word_id
        HAVING SUM(fl.is_correct) = COUNT(*)
           AND COUNT(*) = CASE WHEN MAX(fl.is_review) = 1 THEN 1 ELSE 3 END
           AND COALESCE((SELECT q.is_correct FROM word_practice_records q
                         WHERE q.session_id = fl.session_id AND q.word_id = fl.word_id AND q.kind = 'review'
                         ORDER BY q.created_at, q.id LIMIT 1), 1) = 1
    )"#;

/// 长期掌握的记忆等级下限（见 `services::srs`）
pub const SRS_MASTERED_BOX: i64 = 4;
/// 已学（完成过一次含该词的练习）的记忆等级下限：用于学习单词数、首页计划进度
pub const SRS_LEARNED_BOX: i64 = 1;

/// 学习活动：单词拼读完成、计划里的短文作答完成、只朗读的短文任务读完、计划里的模拟考试交卷（不含素材上的自由练习）。
/// 列 plan_id, at（完成时刻，UTC）, active_ms（有效时长；只朗读的是记下的朗读时长，模拟考试是各部分用时之和）, kind（words / passage / exam）。
/// 学习日、连续学习、练习时长、热力图都按它算
pub const ACTIVITY_CTE: &str = r#"
    activity AS (
        SELECT ps.plan_id, ps.end_time AS at, ps.active_time AS active_ms, 'words' AS kind
        FROM practice_sessions ps
        WHERE ps.completed = TRUE AND ps.end_time IS NOT NULL
        UNION ALL
        SELECT pa.plan_id, pa.completed_at, pa.active_time, 'passage'
        FROM passage_attempts pa
        WHERE pa.status = 'completed' AND pa.plan_id IS NOT NULL AND pa.completed_at IS NOT NULL
        UNION ALL
        SELECT spp.plan_id, spp.completed_at, spp.read_ms, 'passage'
        FROM study_plan_passages spp
        WHERE spp.completed_at IS NOT NULL AND spp.attempt_id IS NULL
        UNION ALL
        SELECT ea.plan_id, ea.submitted_at,
               COALESCE((SELECT SUM(je.value) FROM json_each(ea.section_elapsed) je), 0), 'exam'
        FROM exam_attempts ea
        WHERE ea.status != 'in_progress' AND ea.plan_id IS NOT NULL AND ea.submitted_at IS NOT NULL
    )"#;

/// 学过的时刻与有效时长（D87 学习成长与首页热力图共用，需与 ACTIVITY_CTE 一起使用）：列 at（UTC）, active_ms。
/// 计划里的学习活动（不含已删除计划）、素材上自由做的题组与模拟考试（交了卷的）、对话练习的每一段计时（089）、
/// 删掉 / 清零的记录留下的时长（`growth_archive`，087，D93：原记录已经不在，不会重复）
pub const STUDY_TIME_CTE: &str = r#"
    study_time AS (
        SELECT a.at, a.active_ms FROM activity a
        JOIN study_plans sp ON sp.id = a.plan_id
        WHERE sp.deleted_at IS NULL
        UNION ALL
        SELECT completed_at, active_time FROM passage_attempts
        WHERE status = 'completed' AND plan_id IS NULL AND completed_at IS NOT NULL
        UNION ALL
        SELECT ea.submitted_at,
               COALESCE((SELECT SUM(je.value) FROM json_each(ea.section_elapsed) je), 0)
        FROM exam_attempts ea
        WHERE ea.status != 'in_progress' AND ea.plan_id IS NULL AND ea.submitted_at IS NOT NULL
        UNION ALL
        SELECT at, active_ms FROM dialogue_time
        UNION ALL
        SELECT at, active_ms FROM growth_archive WHERE active_ms > 0
    )"#;

/// 学习日：有学习活动的本地日期（全部计划或一个计划，不含已删除计划）。连续天数等按此计算。
pub async fn study_dates(
    pool: &sqlx::SqlitePool,
    plan_id: Option<i64>,
) -> Result<Vec<chrono::NaiveDate>, sqlx::Error> {
    let dates: Vec<String> = sqlx::query_scalar(&format!(
        "WITH {}
         SELECT DISTINCT DATE(a.at, 'localtime') FROM activity a
         JOIN study_plans sp ON sp.id = a.plan_id
         WHERE sp.deleted_at IS NULL AND (?1 IS NULL OR a.plan_id = ?1)",
        ACTIVITY_CTE
    ))
    .bind(plan_id)
    .fetch_all(pool)
    .await?;
    Ok(dates
        .iter()
        .filter_map(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
        .collect())
}

/// 连续学习天数：从今天往前数连续有学习的天数；今天还没学时允许从昨天开始数（只在起点允许一次）。
pub fn streak_days(dates: &[chrono::NaiveDate], today: chrono::NaiveDate) -> i32 {
    use std::collections::HashSet;
    let set: HashSet<_> = dates.iter().copied().collect();
    let one = chrono::Duration::days(1);
    let mut day = if set.contains(&today) {
        today
    } else {
        today - one
    };
    let mut streak = 0;
    while set.contains(&day) {
        streak += 1;
        day -= one;
    }
    streak
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn streak_counts_consecutive_days_only() {
        let today = d("2026-10-07");
        assert_eq!(
            streak_days(&[d("2026-10-07"), d("2026-10-06"), d("2026-10-05")], today),
            3
        );
        // 今天还没学：从昨天数
        assert_eq!(streak_days(&[d("2026-10-06"), d("2026-10-05")], today), 2);
        // 昨天空档：今天和前天不连续
        assert_eq!(streak_days(&[d("2026-10-07"), d("2026-10-05")], today), 1);
        // 今天、昨天都没学
        assert_eq!(streak_days(&[d("2026-10-05"), d("2026-10-04")], today), 0);
        // 超过 30 天也能数
        let long: Vec<_> = (0..45).map(|i| today - chrono::Duration::days(i)).collect();
        assert_eq!(streak_days(&long, today), 45);
        assert_eq!(streak_days(&[], today), 0);
    }
}
