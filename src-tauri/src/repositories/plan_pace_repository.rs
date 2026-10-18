//! 计划就地调整（改节奏 / 追加词汇本）的数据访问：只动“还没练过”的新词日，
//! 已练过的日程、复习条目与 `study_plan_words.srs_*` 一律不动（authoring-flows-redesign B5）。

use crate::error::AppResult;
use crate::types::common::Id;
use sqlx::{Row, SqliteConnection};

/// 还没练过的日程里的一个新词条目
#[derive(Debug, Clone)]
pub struct OpenNewWord {
    pub row_id: Id,
    pub schedule_date: String,
    pub word_id: Id,
    pub wordbook_id: Id,
    pub priority: String,
    pub difficulty_level: i32,
}

// “还没练过”的日程 = 没有任何练习会话、也没标记练完：
//   COALESCE(s.status, '') != 'completed' AND NOT EXISTS (练习会话)；下面几处 SQL 写同一条件（静态 SQL 便于 check-sql 检查）

/// 还没练过的日程里的新词，按日期、再按原排入顺序（保持 AI / 默认顺序）
pub async fn open_new_words_conn(
    conn: &mut SqliteConnection,
    plan_id: Id,
) -> AppResult<Vec<OpenNewWord>> {
    let rows = sqlx::query(
        "SELECT sw.id, s.schedule_date, sw.word_id, sw.wordbook_id, sw.priority, sw.difficulty_level
         FROM study_plan_schedule_words sw
         JOIN study_plan_schedules s ON s.id = sw.schedule_id
         WHERE s.plan_id = ? AND sw.is_review = FALSE AND COALESCE(s.status, '') != 'completed' AND NOT EXISTS (SELECT 1 FROM practice_sessions ps WHERE ps.schedule_id = s.id)
         ORDER BY s.schedule_date, sw.id"
    )
    .bind(plan_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| OpenNewWord {
            row_id: r.get(0),
            schedule_date: r.get(1),
            word_id: r.get(2),
            wordbook_id: r.get(3),
            priority: r.get(4),
            difficulty_level: r.get(5),
        })
        .collect())
}

/// 还没练过的日程里的新词及其文字（给学习顺序排序用），顺序同 `open_new_words_conn`；
/// 返回 (word_id, 单词, wordbook_id, 释义)
pub async fn open_new_word_texts_conn(
    conn: &mut SqliteConnection,
    plan_id: Id,
) -> AppResult<Vec<(Id, String, Id, Option<String>)>> {
    let rows = sqlx::query(
        "SELECT sw.word_id, w.word, sw.wordbook_id, w.meaning
         FROM study_plan_schedule_words sw
         JOIN study_plan_schedules s ON s.id = sw.schedule_id
         JOIN words w ON w.id = sw.word_id
         WHERE s.plan_id = ? AND sw.is_review = FALSE AND COALESCE(s.status, '') != 'completed' AND NOT EXISTS (SELECT 1 FROM practice_sessions ps WHERE ps.schedule_id = s.id)
         ORDER BY s.schedule_date, sw.id"
    )
    .bind(plan_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| (r.get(0), r.get(1), r.get(2), r.get(3)))
        .collect())
}

/// 删除日程单词条目
pub async fn delete_schedule_word_rows_conn(
    conn: &mut SqliteConnection,
    row_ids: &[Id],
) -> AppResult<()> {
    for id in row_ids {
        sqlx::query("DELETE FROM study_plan_schedule_words WHERE id = ?")
            .bind(id)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

/// 某天的日程：Some((id, 是否还没练过))
pub async fn schedule_on_date_conn(
    conn: &mut SqliteConnection,
    plan_id: Id,
    date: &str,
) -> AppResult<Option<(Id, bool)>> {
    let row = sqlx::query(
        "SELECT s.id, (COALESCE(s.status, '') != 'completed' AND NOT EXISTS (SELECT 1 FROM practice_sessions ps WHERE ps.schedule_id = s.id)) AS open FROM study_plan_schedules s WHERE s.plan_id = ? AND s.schedule_date = ?"
    )
    .bind(plan_id)
    .bind(date)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.map(|r| (r.get::<Id, _>(0), r.get::<bool, _>(1))))
}

/// 新建一天的日程（day_number 先用不冲突的临时负数，最后由 `renumber_days_conn` 统一编号）
pub async fn create_schedule_conn(
    conn: &mut SqliteConnection,
    plan_id: Id,
    date: &str,
    temp_day_number: i64,
) -> AppResult<Id> {
    Ok(sqlx::query(
        "INSERT INTO study_plan_schedules (plan_id, day_number, schedule_date, status, created_at, updated_at)
         VALUES (?, ?, ?, 'not-started', strftime('%Y-%m-%dT%H:%M:%fZ','now'), strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
    )
    .bind(plan_id)
    .bind(temp_day_number)
    .bind(date)
    .execute(&mut *conn)
    .await?
    .last_insert_rowid())
}

/// 往日程里放一个新词
#[allow(clippy::too_many_arguments)]
pub async fn insert_new_word_conn(
    conn: &mut SqliteConnection,
    schedule_id: Id,
    word_id: Id,
    wordbook_id: Id,
    priority: &str,
    difficulty_level: i32,
) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO study_plan_schedule_words
           (schedule_id, word_id, wordbook_id, is_review, priority, difficulty_level, created_at)
         VALUES (?, ?, ?, FALSE, ?, ?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
    )
    .bind(schedule_id)
    .bind(word_id)
    .bind(wordbook_id)
    .bind(priority)
    .bind(difficulty_level)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 重算计划全部日程的新词 / 复习 / 总数，并删除变空且没练过的日程
pub async fn recount_and_prune_conn(conn: &mut SqliteConnection, plan_id: Id) -> AppResult<()> {
    sqlx::query(
        "UPDATE study_plan_schedules SET
            new_words_count = (SELECT COUNT(*) FROM study_plan_schedule_words sw WHERE sw.schedule_id = study_plan_schedules.id AND sw.is_review = FALSE),
            review_words_count = (SELECT COUNT(*) FROM study_plan_schedule_words sw WHERE sw.schedule_id = study_plan_schedules.id AND sw.is_review = TRUE),
            total_words_count = (SELECT COUNT(*) FROM study_plan_schedule_words sw WHERE sw.schedule_id = study_plan_schedules.id),
            updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
         WHERE plan_id = ?",
    )
    .bind(plan_id)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "DELETE FROM study_plan_schedules WHERE id IN (
            SELECT s.id FROM study_plan_schedules s
            WHERE s.plan_id = ? AND s.total_words_count = 0 AND COALESCE(s.status, '') != 'completed' AND NOT EXISTS (SELECT 1 FROM practice_sessions ps WHERE ps.schedule_id = s.id))"
    )
    .bind(plan_id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 先把 day_number 全部改成不冲突的负数（day_number 在计划内唯一）
pub async fn clear_day_numbers_conn(conn: &mut SqliteConnection, plan_id: Id) -> AppResult<()> {
    sqlx::query("UPDATE study_plan_schedules SET day_number = -id WHERE plan_id = ?")
        .bind(plan_id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// 按日期顺序重新编号第几天
pub async fn renumber_days_conn(conn: &mut SqliteConnection, plan_id: Id) -> AppResult<()> {
    clear_day_numbers_conn(conn, plan_id).await?;
    let ids: Vec<Id> = sqlx::query_scalar(
        "SELECT id FROM study_plan_schedules WHERE plan_id = ? ORDER BY schedule_date",
    )
    .bind(plan_id)
    .fetch_all(&mut *conn)
    .await?;
    for (i, id) in ids.iter().enumerate() {
        sqlx::query("UPDATE study_plan_schedules SET day_number = ? WHERE id = ?")
            .bind(i as i64 + 1)
            .bind(id)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

/// 最后一个新词日（没有新词时为 None）
pub async fn last_new_word_date_conn(
    conn: &mut SqliteConnection,
    plan_id: Id,
) -> AppResult<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT MAX(s.schedule_date) FROM study_plan_schedules s
         WHERE s.plan_id = ? AND s.new_words_count > 0",
    )
    .bind(plan_id)
    .fetch_one(&mut *conn)
    .await?)
}

/// 保存节奏与结束日期，并按计划单词重算总词数
pub async fn save_pace_conn(
    conn: &mut SqliteConnection,
    plan_id: Id,
    daily_new_words: i32,
    end_date: Option<&str>,
) -> AppResult<()> {
    sqlx::query(
        "UPDATE study_plans SET
            daily_new_words = ?1,
            end_date = COALESCE(?2, end_date),
            total_words = (SELECT COUNT(*) FROM study_plan_words WHERE plan_id = ?3),
            updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
         WHERE id = ?3",
    )
    .bind(daily_new_words)
    .bind(end_date)
    .bind(plan_id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 这些词汇本里还不在计划中的词（按 id 与拼写去重，保持词汇本内顺序）：(word_id, word, wordbook_id, meaning)
pub async fn words_not_in_plan_conn(
    conn: &mut SqliteConnection,
    plan_id: Id,
    book_ids: &[Id],
) -> AppResult<Vec<(Id, String, Id, Option<String>)>> {
    let mut found = Vec::new();
    for book_id in book_ids {
        let rows: Vec<(Id, String, Id, Option<String>)> = sqlx::query_as(
            "SELECT w.id, w.word, w.word_book_id, w.meaning FROM words w
             WHERE w.word_book_id = ?1
               AND NOT EXISTS (SELECT 1 FROM study_plan_words spw WHERE spw.plan_id = ?2 AND spw.word_id = w.id)
               AND NOT EXISTS (SELECT 1 FROM study_plan_words spw JOIN words pw ON pw.id = spw.word_id
                               WHERE spw.plan_id = ?2 AND LOWER(pw.word) = LOWER(w.word))
             ORDER BY w.id",
        )
        .bind(book_id)
        .bind(plan_id)
        .fetch_all(&mut *conn)
        .await?;
        found.extend(rows);
    }
    Ok(found)
}

/// 计划里已有的词：单词编号与小写写法（加素材时去重：同一个词只学一次）
pub async fn plan_word_keys_conn(
    conn: &mut SqliteConnection,
    plan_id: Id,
) -> AppResult<(
    std::collections::HashSet<Id>,
    std::collections::HashSet<String>,
)> {
    let rows: Vec<(Id, String)> = sqlx::query_as(
        "SELECT w.id, LOWER(w.word) FROM study_plan_words spw JOIN words w ON w.id = spw.word_id WHERE spw.plan_id = ?",
    )
    .bind(plan_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok((
        rows.iter().map(|r| r.0).collect(),
        rows.into_iter().map(|r| r.1).collect(),
    ))
}

/// 计划的练习方法、计划天数（没记时为 0）与开始日
pub async fn period_conn(
    conn: &mut SqliteConnection,
    plan_id: Id,
) -> AppResult<Option<(String, i64, Option<String>)>> {
    Ok(sqlx::query_as(
        "SELECT practice_mode, COALESCE(study_period_days, 0), start_date FROM study_plans WHERE id = ?",
    )
    .bind(plan_id)
    .fetch_optional(&mut *conn)
    .await?)
}

/// 词全都点了「我已掌握」的日子（在单词列表里标的）：算练完，并去掉那天一题没答的未完成练习——
/// 否则「继续学习」一直停在这一天、首页一直提示继续练习（D80 审查）
pub async fn finish_all_known_days_conn(conn: &mut SqliteConnection, plan_id: Id) -> AppResult<()> {
    let all_known = "SELECT s.id FROM study_plan_schedules s
         WHERE s.plan_id = ?1 AND COALESCE(s.status, '') != 'completed'
           AND EXISTS (SELECT 1 FROM study_plan_schedule_words sw WHERE sw.schedule_id = s.id)
           AND NOT EXISTS (SELECT 1 FROM study_plan_schedule_words sw
                           WHERE sw.schedule_id = s.id AND NOT EXISTS (
                               SELECT 1 FROM study_plan_words spw
                               WHERE spw.plan_id = ?1 AND spw.word_id = sw.word_id AND spw.known_at IS NOT NULL))";
    sqlx::query(&format!(
        "DELETE FROM practice_sessions WHERE completed = FALSE AND schedule_id IN ({all_known})
           AND NOT EXISTS (SELECT 1 FROM word_practice_records r WHERE r.session_id = practice_sessions.id)"
    ))
    .bind(plan_id)
    .execute(&mut *conn)
    .await?;
    sqlx::query(&format!(
        "UPDATE study_plan_schedules SET status = 'completed', updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
         WHERE id IN ({all_known})"
    ))
    .bind(plan_id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 直接写回结束日（建计划时按真正的练习方法重算前用）
pub async fn restore_end_date_conn(
    conn: &mut SqliteConnection,
    plan_id: Id,
    end_date: &str,
) -> AppResult<()> {
    sqlx::query("UPDATE study_plans SET end_date = ? WHERE id = ?")
        .bind(end_date)
        .bind(plan_id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// 改计划天数（D77）：记下天数；给了结束日（标准练法：用户定的周期）一起改
pub async fn set_period_conn(
    conn: &mut SqliteConnection,
    plan_id: Id,
    days: i64,
    end_date: Option<&str>,
) -> AppResult<()> {
    sqlx::query(
        "UPDATE study_plans SET study_period_days = ?1, end_date = COALESCE(?2, end_date),
             updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
         WHERE id = ?3",
    )
    .bind(days)
    .bind(end_date)
    .bind(plan_id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 计划当前的每天新词数（旧计划没有记录时按 10）
pub async fn daily_new_words_conn(conn: &mut SqliteConnection, plan_id: Id) -> AppResult<i32> {
    Ok(
        sqlx::query_scalar("SELECT COALESCE(daily_new_words, 10) FROM study_plans WHERE id = ?")
            .bind(plan_id)
            .fetch_one(&mut *conn)
            .await?,
    )
}

/// 把单词加入计划（未学：srs_box 等取默认值 0）
pub async fn insert_plan_word_conn(
    conn: &mut SqliteConnection,
    plan_id: Id,
    word_id: Id,
) -> AppResult<()> {
    sqlx::query("INSERT OR IGNORE INTO study_plan_words (plan_id, word_id) VALUES (?, ?)")
        .bind(plan_id)
        .bind(word_id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

// ==================== 熟词（D70） ====================

fn ids_json(ids: &[Id]) -> String {
    serde_json::to_string(ids).unwrap_or_else(|_| "[]".into())
}

/// 标为熟词：记忆等级 5、不再复习；返回实际标上的词数（已经是熟词的不重复标）
pub async fn mark_known_conn(
    conn: &mut SqliteConnection,
    plan_id: Id,
    word_ids: &[Id],
) -> AppResult<u64> {
    Ok(sqlx::query(
        "UPDATE study_plan_words SET known_at = ?, srs_box = 5, srs_due = NULL
         WHERE plan_id = ? AND known_at IS NULL AND word_id IN (SELECT value FROM json_each(?))",
    )
    .bind(crate::time::now_utc())
    .bind(plan_id)
    .bind(ids_json(word_ids))
    .execute(&mut *conn)
    .await?
    .rows_affected())
}

/// 熟词从还没练过的日程里拿掉（新词与复习条目）
pub async fn delete_open_rows_for_words_conn(
    conn: &mut SqliteConnection,
    plan_id: Id,
    word_ids: &[Id],
) -> AppResult<()> {
    sqlx::query(
        "DELETE FROM study_plan_schedule_words
         WHERE word_id IN (SELECT value FROM json_each(?2)) AND schedule_id IN (
             SELECT s.id FROM study_plan_schedules s
             WHERE s.plan_id = ?1 AND COALESCE(s.status, '') != 'completed'
               AND NOT EXISTS (SELECT 1 FROM practice_sessions ps WHERE ps.schedule_id = s.id))",
    )
    .bind(plan_id)
    .bind(ids_json(word_ids))
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 计划里没有排进任何新词日的词（单词编号, 单词, 词汇本编号）：例如在单词列表里标过「我已掌握」、
/// 被拿出日程后又重新学习的
pub async fn unscheduled_words_conn(
    conn: &mut SqliteConnection,
    plan_id: Id,
) -> AppResult<Vec<(Id, String, Id)>> {
    Ok(sqlx::query_as(
        "SELECT spw.word_id, w.word, w.word_book_id FROM study_plan_words spw JOIN words w ON w.id = spw.word_id
         WHERE spw.plan_id = ?1 AND spw.known_at IS NULL AND spw.srs_box = 0
           AND NOT EXISTS (SELECT 1 FROM study_plan_schedule_words sw
                           JOIN study_plan_schedules s ON s.id = sw.schedule_id
                           WHERE s.plan_id = ?1 AND sw.word_id = spw.word_id AND sw.is_review = FALSE)
         ORDER BY spw.id",
    )
    .bind(plan_id)
    .fetch_all(&mut *conn)
    .await?)
}

/// 练习中点「我已掌握」（D73）：这个词在本次练习里还没作答的步骤记为免做（kind skip，算首答对），
/// 和「一次写对就过」同一种记录，所以练习结果、正确率、本次通过、掌握都照常算它，只是另外标出跳过了多少。
/// 已经作答过的步骤保留原来的结果。新词三步，复习词只有第三步
pub async fn record_known_in_session_conn(
    conn: &mut SqliteConnection,
    plan_id: Id,
    session_id: &str,
    word_ids: &[Id],
    now: &str,
) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO word_practice_records
             (session_id, word_id, plan_word_id, step, user_input, is_correct, time_spent, attempts, kind, created_at)
         SELECT ps.id, sw.word_id, sw.id, st.step, '', TRUE, 0, 1, 'skip', ?4
         FROM practice_sessions ps
         JOIN study_plan_schedule_words sw ON sw.schedule_id = ps.schedule_id
         JOIN (SELECT 1 AS step UNION ALL SELECT 2 UNION ALL SELECT 3) st
           ON sw.is_review = FALSE OR st.step = 3
         WHERE ps.id = ?2 AND ps.plan_id = ?1 AND ps.completed = FALSE
           AND sw.word_id IN (SELECT value FROM json_each(?3))
           AND NOT EXISTS (SELECT 1 FROM word_practice_records r
                           WHERE r.session_id = ps.id AND r.word_id = sw.word_id AND r.step = st.step
                             AND r.kind IN ('learn', 'skip', 'recognize'))",
    )
    .bind(plan_id)
    .bind(session_id)
    .bind(ids_json(word_ids))
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 移出熟词：学过的（练过一次以上）回到 1 级、明天复习；没学过的回到未学。
/// 返回没学过的词（单词编号, 单词, 词汇本编号），要作为新词重新排进日程
pub async fn unmark_known_conn(
    conn: &mut SqliteConnection,
    plan_id: Id,
    word_ids: &[Id],
    tomorrow: &str,
) -> AppResult<Vec<(Id, String, Id)>> {
    // 没有记忆记录的（标的时候还没真正练过，包括在练习里直接点了「我已掌握」的新词）当新词重新排；
    // 那天练完的日子里原来那条新词记录留着（是那天的历史）
    let fresh: Vec<(Id, String, Id)> = sqlx::query_as(
        "SELECT spw.word_id, w.word, w.word_book_id FROM study_plan_words spw JOIN words w ON w.id = spw.word_id
         WHERE spw.plan_id = ? AND spw.known_at IS NOT NULL AND spw.srs_last IS NULL
           AND spw.word_id IN (SELECT value FROM json_each(?))
         ORDER BY spw.id",
    )
    .bind(plan_id)
    .bind(ids_json(word_ids))
    .fetch_all(&mut *conn)
    .await?;
    sqlx::query(
        "UPDATE study_plan_words
         SET known_at = NULL,
             srs_box = CASE WHEN srs_last IS NULL THEN 0 ELSE 1 END,
             srs_due = CASE WHEN srs_last IS NULL THEN NULL ELSE ? END
         WHERE plan_id = ? AND known_at IS NOT NULL AND word_id IN (SELECT value FROM json_each(?))",
    )
    .bind(tomorrow)
    .bind(plan_id)
    .bind(ids_json(word_ids))
    .execute(&mut *conn)
    .await?;
    Ok(fresh)
}

/// 改计划的练法（D70）
pub async fn set_practice_mode_conn(
    conn: &mut SqliteConnection,
    plan_id: Id,
    mode: &str,
) -> AppResult<()> {
    sqlx::query(
        "UPDATE study_plans SET practice_mode = ?, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id = ?",
    )
    .bind(mode)
    .bind(plan_id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}
