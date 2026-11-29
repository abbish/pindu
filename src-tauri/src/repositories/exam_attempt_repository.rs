//! 模拟考试的作答：exam_attempts / exam_responses 的唯一 SQL owner（迁移 081）。
//! 作答逐题存库，所以能中途退出后接着考。

use crate::error::{AppError, AppResult};
use crate::types::common::Id;
use crate::types::exam::{ItemResponse, ReportedScore, ResponseFeedback};
use serde::de::DeserializeOwned;
use serde::Serialize;
use sqlx::sqlite::SqliteRow;
use sqlx::{Row, SqliteConnection, SqlitePool};
use std::collections::HashMap;
use std::sync::Arc;

fn json<T: Serialize>(value: &T) -> AppResult<String> {
    serde_json::to_string(value).map_err(|e| AppError::InternalError(e.to_string()))
}

fn from_json<T: DeserializeOwned>(raw: &str, what: &str) -> AppResult<T> {
    serde_json::from_str(raw)
        .map_err(|e| AppError::InternalError(format!("作答数据读不出来（{what}）：{e}")))
}

/// 一次作答的行
#[derive(Debug, Clone)]
pub struct AttemptRow {
    pub id: Id,
    pub exam_id: Id,
    pub plan_id: Option<Id>,
    pub status: String,
    pub section_elapsed: HashMap<String, i64>,
    /// 听力材料已播遍数（短文编号 → 遍数，迁移 088）
    pub listen_plays: HashMap<Id, u32>,
    pub current_section: Option<Id>,
    pub score: Option<f64>,
    pub total: Option<f64>,
    pub reported: Option<ReportedScore>,
    pub grading_error: Option<String>,
    pub started_at: String,
    pub submitted_at: Option<String>,
    pub graded_at: Option<String>,
}

/// 一道题的作答行
#[derive(Debug, Clone)]
pub struct ResponseRow {
    pub item_id: Id,
    pub response: ItemResponse,
    pub score: Option<f64>,
    pub max_score: Option<f64>,
    pub feedback: Option<ResponseFeedback>,
}

/// 作答页要的短文信息
#[derive(Debug, Clone)]
pub struct PassageBrief {
    pub title: String,
    pub sentences: Vec<String>,
    pub is_clip: bool,
}

const ATTEMPT_SELECT: &str =
    "SELECT id, exam_id, plan_id, status, section_elapsed, listen_plays, current_section, score,
        total, reported, grading_error, started_at, submitted_at, graded_at FROM exam_attempts";

fn row_to_attempt(r: &SqliteRow) -> AppResult<AttemptRow> {
    let reported: Option<String> = r.get("reported");
    Ok(AttemptRow {
        id: r.get("id"),
        exam_id: r.get("exam_id"),
        plan_id: r.get("plan_id"),
        status: r.get("status"),
        section_elapsed: from_json(&r.get::<String, _>("section_elapsed"), "各部分用时")?,
        listen_plays: from_json(&r.get::<String, _>("listen_plays"), "听力播放遍数")?,
        current_section: r.get("current_section"),
        score: r.get("score"),
        total: r.get("total"),
        reported: reported.map(|r| from_json(&r, "参考分")).transpose()?,
        grading_error: r.get("grading_error"),
        started_at: r.get("started_at"),
        submitted_at: r.get("submitted_at"),
        graded_at: r.get("graded_at"),
    })
}

pub struct ExamAttemptRepository {
    pool: Arc<SqlitePool>,
}

impl ExamAttemptRepository {
    pub fn new(pool: Arc<SqlitePool>) -> Self {
        Self { pool }
    }

    pub async fn begin(&self) -> AppResult<sqlx::Transaction<'static, sqlx::Sqlite>> {
        Ok(self.pool.begin().await?)
    }

    /// 这份试卷（同一个计划，或都是自由作答）没交卷的那次
    pub async fn find_open(&self, exam_id: Id, plan_id: Option<Id>) -> AppResult<Option<Id>> {
        Ok(sqlx::query_scalar(
            "SELECT id FROM exam_attempts WHERE exam_id = ? AND status = 'in_progress'
               AND plan_id IS ? ORDER BY id DESC LIMIT 1",
        )
        .bind(exam_id)
        .bind(plan_id)
        .fetch_optional(self.pool.as_ref())
        .await?)
    }

    pub async fn insert(&self, exam_id: Id, plan_id: Option<Id>) -> AppResult<Id> {
        Ok(sqlx::query(
            "INSERT INTO exam_attempts (exam_id, plan_id, status, section_elapsed, started_at)
             VALUES (?, ?, 'in_progress', '{}', ?)",
        )
        .bind(exam_id)
        .bind(plan_id)
        .bind(crate::time::now_utc())
        .execute(self.pool.as_ref())
        .await?
        .last_insert_rowid())
    }

    pub async fn find(&self, id: Id) -> AppResult<Option<AttemptRow>> {
        let row = sqlx::query(&format!("{ATTEMPT_SELECT} WHERE id = ?"))
            .bind(id)
            .fetch_optional(self.pool.as_ref())
            .await?;
        row.as_ref().map(row_to_attempt).transpose()
    }

    /// 一份试卷的全部作答，最早的在前
    pub async fn list(&self, exam_id: Id) -> AppResult<Vec<AttemptRow>> {
        let rows = sqlx::query(&format!(
            "{ATTEMPT_SELECT} WHERE exam_id = ? ORDER BY started_at, id"
        ))
        .bind(exam_id)
        .fetch_all(self.pool.as_ref())
        .await?;
        rows.iter().map(row_to_attempt).collect()
    }

    pub async fn responses(&self, attempt_id: Id) -> AppResult<Vec<ResponseRow>> {
        let mut conn = self.pool.acquire().await?;
        Self::responses_conn(&mut conn, attempt_id).await
    }

    pub async fn responses_conn(
        conn: &mut SqliteConnection,
        attempt_id: Id,
    ) -> AppResult<Vec<ResponseRow>> {
        let rows = sqlx::query(
            "SELECT item_id, response, score, max_score, feedback FROM exam_responses
             WHERE attempt_id = ? ORDER BY item_id",
        )
        .bind(attempt_id)
        .fetch_all(&mut *conn)
        .await?;
        rows.iter()
            .map(|r| {
                let feedback: Option<String> = r.get("feedback");
                Ok(ResponseRow {
                    item_id: r.get("item_id"),
                    response: from_json(&r.get::<String, _>("response"), "作答")?,
                    score: r.get("score"),
                    max_score: r.get("max_score"),
                    feedback: feedback.map(|f| from_json(&f, "评语")).transpose()?,
                })
            })
            .collect()
    }

    /// 写一道题的作答（改答案时清掉旧分数）
    pub async fn upsert_response_conn(
        conn: &mut SqliteConnection,
        attempt_id: Id,
        item_id: Id,
        response: &ItemResponse,
    ) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO exam_responses (attempt_id, item_id, response, updated_at) VALUES (?, ?, ?, ?)
             ON CONFLICT(attempt_id, item_id) DO UPDATE SET response = excluded.response,
                 score = NULL, max_score = NULL, feedback = NULL, updated_at = excluded.updated_at",
        )
        .bind(attempt_id)
        .bind(item_id)
        .bind(json(response)?)
        .bind(crate::time::now_utc())
        .execute(&mut *conn)
        .await?;
        Ok(())
    }

    pub async fn delete_response_conn(
        conn: &mut SqliteConnection,
        attempt_id: Id,
        item_id: Id,
    ) -> AppResult<()> {
        sqlx::query("DELETE FROM exam_responses WHERE attempt_id = ? AND item_id = ?")
            .bind(attempt_id)
            .bind(item_id)
            .execute(&mut *conn)
            .await?;
        Ok(())
    }

    pub async fn update_progress_conn(
        conn: &mut SqliteConnection,
        attempt_id: Id,
        section_elapsed: &HashMap<String, i64>,
        listen_plays: &HashMap<Id, u32>,
        current_section: Option<Id>,
    ) -> AppResult<()> {
        sqlx::query(
            "UPDATE exam_attempts SET section_elapsed = ?, listen_plays = ?, current_section = ?
             WHERE id = ?",
        )
        .bind(json(section_elapsed)?)
        .bind(json(listen_plays)?)
        .bind(current_section)
        .bind(attempt_id)
        .execute(&mut *conn)
        .await?;
        Ok(())
    }

    /// 写一道题的得分与评语（没作答的题也写一行 0 分时由调用方先 upsert）
    pub async fn set_score_conn(
        conn: &mut SqliteConnection,
        attempt_id: Id,
        item_id: Id,
        score: Option<f64>,
        max_score: f64,
        feedback: Option<&ResponseFeedback>,
    ) -> AppResult<()> {
        sqlx::query(
            "UPDATE exam_responses SET score = ?, max_score = ?, feedback = ?, updated_at = ?
             WHERE attempt_id = ? AND item_id = ?",
        )
        .bind(score)
        .bind(max_score)
        .bind(feedback.map(json).transpose()?)
        .bind(crate::time::now_utc())
        .bind(attempt_id)
        .bind(item_id)
        .execute(&mut *conn)
        .await?;
        Ok(())
    }

    /// 交卷：记下交卷时刻与当时的状态。只改还没交卷的；返回是不是这一次交上的
    /// （false：已经交过卷，或者作答不存在）
    pub async fn mark_submitted_conn(
        conn: &mut SqliteConnection,
        attempt_id: Id,
    ) -> AppResult<bool> {
        let affected = sqlx::query(
            "UPDATE exam_attempts SET status = 'submitted', submitted_at = ? WHERE id = ? AND status = 'in_progress'",
        )
        .bind(crate::time::now_utc())
        .bind(attempt_id)
        .execute(&mut *conn)
        .await?
        .rows_affected();
        Ok(affected == 1)
    }

    /// 写成绩；`graded` 为真时成绩已出（记评分完成时刻）
    pub async fn set_result_conn(
        conn: &mut SqliteConnection,
        attempt_id: Id,
        score: f64,
        total: f64,
        reported: Option<&ReportedScore>,
        graded: bool,
        grading_error: Option<&str>,
    ) -> AppResult<()> {
        sqlx::query(
            "UPDATE exam_attempts SET score = ?, total = ?, reported = ?, grading_error = ?,
                 status = CASE WHEN ? THEN 'graded' ELSE status END,
                 graded_at = CASE WHEN ? THEN ? ELSE graded_at END
             WHERE id = ?",
        )
        .bind(score)
        .bind(total)
        .bind(reported.map(json).transpose()?)
        .bind(grading_error)
        .bind(graded)
        .bind(graded)
        .bind(crate::time::now_utc())
        .bind(attempt_id)
        .execute(&mut *conn)
        .await?;
        Ok(())
    }

    pub async fn delete(&self, attempt_id: Id) -> AppResult<bool> {
        Ok(sqlx::query("DELETE FROM exam_attempts WHERE id = ?")
            .bind(attempt_id)
            .execute(self.pool.as_ref())
            .await?
            .rows_affected()
            > 0)
    }

    /// 作答页要的短文信息（标题、逐句英文、是不是场景片段）
    pub async fn passage_brief(&self, passage_id: Id) -> AppResult<Option<PassageBrief>> {
        let row = sqlx::query(
            "SELECT p.title, p.sentences,
                    EXISTS (SELECT 1 FROM video_clips c WHERE c.passage_id = p.id) AS is_clip
             FROM passages p WHERE p.id = ?",
        )
        .bind(passage_id)
        .fetch_optional(self.pool.as_ref())
        .await?;
        let Some(r) = row else {
            return Ok(None);
        };
        let sentences: Vec<serde_json::Value> =
            serde_json::from_str(&r.get::<String, _>("sentences")).unwrap_or_default();
        Ok(Some(PassageBrief {
            title: r.get("title"),
            sentences: sentences
                .iter()
                .filter_map(|s| s.get("en").and_then(|e| e.as_str()).map(str::to_string))
                .collect(),
            is_clip: r.get::<i64, _>("is_clip") != 0,
        }))
    }
}
