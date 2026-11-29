//! 题组练习记录（D86）：按素材 / 题组 / 种类 / 题型 / 来源列出作答，以及统计用的完成作答与题目。
//! 素材种类：短文（passage）、场景片段（clip，video_clips 里有）、词汇本（word_book，练习载体 passages.word_book_id）。

use crate::error::AppResult;
use crate::repositories::passage_repository::StoredAnswers;
use crate::types::common::Id;
use crate::types::passage::{PracticeRecord, PracticeRecordQuery, PracticeStatsQuery};
use sqlx::sqlite::SqliteRow;
use sqlx::{Row, SqlitePool};
use std::sync::Arc;

/// 每条作答连同所属题组、素材与计划；kind 由素材推导（用作子查询 r）
const RECORDS_FROM: &str = "(
    SELECT a.id AS attempt_id, a.set_id, qs.name AS set_name, a.passage_id,
           COALESCE(wb.title, p.title) AS passage_title,
           CASE WHEN p.word_book_id IS NOT NULL THEN 'word_book'
                WHEN EXISTS (SELECT 1 FROM video_clips vc WHERE vc.passage_id = p.id) THEN 'clip'
                ELSE 'passage' END AS kind,
           p.word_book_id, a.mode, a.status, a.plan_id, sp.name AS plan_name,
           a.objective_correct, a.objective_total, a.open_score, a.open_total, a.active_time,
           a.started_at, a.completed_at, a.answers
    FROM passage_attempts a
    JOIN passage_question_sets qs ON qs.id = a.set_id
    JOIN passages p ON p.id = a.passage_id
    LEFT JOIN word_books wb ON wb.id = p.word_book_id
    LEFT JOIN study_plans sp ON sp.id = a.plan_id
) r";

/// 列表的筛选（?1..?8 依次对应 PracticeRecordQuery 的字段）
const RECORDS_WHERE: &str = "WHERE (?1 IS NULL OR passage_id = ?1)
      AND (?2 IS NULL OR set_id = ?2)
      AND (?3 IS NULL OR word_book_id = ?3)
      AND (?4 IS NULL OR kind = ?4)
      AND (?5 IS NULL OR mode = ?5)
      AND (?6 IS NULL OR (?6 = 'plan' AND plan_id IS NOT NULL) OR (?6 = 'free' AND plan_id IS NULL))
      AND (?7 IS NULL OR status = ?7)";

/// 统计范围（?1..?5：passage_id / word_book_id / set_id / mode / kind），作用在题组与素材上
const SCOPE_WHERE: &str = "WHERE (?1 IS NULL OR p.id = ?1)
      AND (?2 IS NULL OR p.word_book_id = ?2)
      AND (?3 IS NULL OR qs.id = ?3)
      AND (?4 IS NULL OR qs.mode = ?4)
      AND (?5 IS NULL OR ?5 = CASE WHEN p.word_book_id IS NOT NULL THEN 'word_book'
                                   WHEN EXISTS (SELECT 1 FROM video_clips vc WHERE vc.passage_id = p.id) THEN 'clip'
                                   ELSE 'passage' END)";

/// 统计范围里作答的来源（?6：plan 计划里做的 / free 自由练习），作用在作答 a 上
const SOURCE_WHERE: &str =
    "(?6 IS NULL OR (?6 = 'plan' AND a.plan_id IS NOT NULL) OR (?6 = 'free' AND a.plan_id IS NULL))";

/// 统计用的一次完成作答
pub struct CompletedAttemptRow {
    pub attempt_id: Id,
    pub set_id: Id,
    pub objective_correct: i64,
    pub objective_total: i64,
    pub open_score: Option<i64>,
    pub open_total: Option<i64>,
    pub active_time: i64,
    pub completed_at: String,
    pub answers: StoredAnswers,
}

/// 统计范围里的题组
pub struct ScopeSetRow {
    pub set_id: Id,
    pub set_name: String,
    pub mode: String,
}

/// 统计范围里的题目：题型与词汇理解练的词
pub struct ScopeQuestionRow {
    pub question_id: Id,
    pub kind: String,
    pub word: Option<String>,
}

pub struct PracticeRecordRepository {
    pool: Arc<SqlitePool>,
}

fn record_from_row(r: &SqliteRow) -> PracticeRecord {
    PracticeRecord {
        attempt_id: r.get("attempt_id"),
        set_id: r.get("set_id"),
        set_name: r.get("set_name"),
        passage_id: r.get("passage_id"),
        passage_title: r.get("passage_title"),
        kind: r.get("kind"),
        word_book_id: r.get("word_book_id"),
        mode: r.get("mode"),
        status: r.get("status"),
        plan_id: r.get("plan_id"),
        plan_name: r.get("plan_name"),
        objective_correct: r.get("objective_correct"),
        objective_total: r.get("objective_total"),
        open_score: r.get("open_score"),
        open_total: r.get("open_total"),
        percent: None,
        active_time: r.get("active_time"),
        started_at: r.get("started_at"),
        completed_at: r.get("completed_at"),
    }
}

impl PracticeRecordRepository {
    pub fn new(pool: Arc<SqlitePool>) -> Self {
        Self { pool }
    }

    /// 一页作答：没做完的在前，其余按完成时间新到旧；返回 (这一页, 总数)
    pub async fn records(
        &self,
        q: &PracticeRecordQuery,
        limit: i64,
        offset: i64,
    ) -> AppResult<(Vec<PracticeRecord>, i64)> {
        let total: i64 = sqlx::query_scalar(&format!(
            "SELECT COUNT(*) FROM {} {}",
            RECORDS_FROM, RECORDS_WHERE
        ))
        .bind(q.passage_id)
        .bind(q.set_id)
        .bind(q.word_book_id)
        .bind(q.kind.as_deref())
        .bind(q.mode.as_deref())
        .bind(q.source.as_deref())
        .bind(q.status.as_deref())
        .fetch_one(self.pool.as_ref())
        .await?;
        let rows = sqlx::query(&format!(
            "SELECT * FROM {} {}
             ORDER BY status = 'in_progress' DESC, COALESCE(completed_at, started_at) DESC, attempt_id DESC
             LIMIT ?8 OFFSET ?9",
            RECORDS_FROM, RECORDS_WHERE
        ))
        .bind(q.passage_id)
        .bind(q.set_id)
        .bind(q.word_book_id)
        .bind(q.kind.as_deref())
        .bind(q.mode.as_deref())
        .bind(q.source.as_deref())
        .bind(q.status.as_deref())
        .bind(limit)
        .bind(offset)
        .fetch_all(self.pool.as_ref())
        .await?;
        Ok((rows.iter().map(record_from_row).collect(), total))
    }

    /// 范围里完成的作答，按完成时间旧到新
    pub async fn completed_attempts(
        &self,
        q: &PracticeStatsQuery,
    ) -> AppResult<Vec<CompletedAttemptRow>> {
        let rows = sqlx::query(&format!(
            "SELECT a.id, a.set_id, a.objective_correct, a.objective_total, a.open_score, a.open_total,
                    a.active_time, a.completed_at, a.answers
             FROM passage_attempts a
             JOIN passage_question_sets qs ON qs.id = a.set_id
             JOIN passages p ON p.id = a.passage_id
             {} AND {} AND a.status = 'completed' AND a.completed_at IS NOT NULL
             ORDER BY a.completed_at, a.id", SCOPE_WHERE, SOURCE_WHERE
        ))
        .bind(q.passage_id)
        .bind(q.word_book_id)
        .bind(q.set_id)
        .bind(q.mode.as_deref())
        .bind(q.kind.as_deref())
        .bind(q.source.as_deref())
        .fetch_all(self.pool.as_ref())
        .await?;
        Ok(rows
            .iter()
            .map(|r| CompletedAttemptRow {
                attempt_id: r.get("id"),
                set_id: r.get("set_id"),
                objective_correct: r.get("objective_correct"),
                objective_total: r.get("objective_total"),
                open_score: r.get("open_score"),
                open_total: r.get("open_total"),
                active_time: r.get("active_time"),
                completed_at: r.get("completed_at"),
                answers: r
                    .get::<Option<String>, _>("answers")
                    .and_then(|s| serde_json::from_str(&s).ok())
                    .unwrap_or_default(),
            })
            .collect())
    }

    /// 范围里没做完的作答数
    pub async fn unfinished_count(&self, q: &PracticeStatsQuery) -> AppResult<i64> {
        Ok(sqlx::query_scalar(&format!(
            "SELECT COUNT(*) FROM passage_attempts a
             JOIN passage_question_sets qs ON qs.id = a.set_id
             JOIN passages p ON p.id = a.passage_id
             {} AND {} AND a.status = 'in_progress'",
            SCOPE_WHERE, SOURCE_WHERE
        ))
        .bind(q.passage_id)
        .bind(q.word_book_id)
        .bind(q.set_id)
        .bind(q.mode.as_deref())
        .bind(q.kind.as_deref())
        .bind(q.source.as_deref())
        .fetch_one(self.pool.as_ref())
        .await?)
    }

    /// 范围里的题组（新到旧）
    pub async fn scope_sets(&self, q: &PracticeStatsQuery) -> AppResult<Vec<ScopeSetRow>> {
        let rows = sqlx::query(&format!(
            "SELECT qs.id, qs.name, qs.mode FROM passage_question_sets qs
             JOIN passages p ON p.id = qs.passage_id
             {}
             ORDER BY qs.created_at DESC, qs.id DESC",
            SCOPE_WHERE
        ))
        .bind(q.passage_id)
        .bind(q.word_book_id)
        .bind(q.set_id)
        .bind(q.mode.as_deref())
        .bind(q.kind.as_deref())
        .fetch_all(self.pool.as_ref())
        .await?;
        Ok(rows
            .iter()
            .map(|r| ScopeSetRow {
                set_id: r.get("id"),
                set_name: r.get("name"),
                mode: r.get("mode"),
            })
            .collect())
    }

    /// 范围里做过的题组的题目
    pub async fn scope_questions(
        &self,
        q: &PracticeStatsQuery,
    ) -> AppResult<Vec<ScopeQuestionRow>> {
        let rows = sqlx::query(&format!(
            "SELECT pq.id, pq.kind, pq.word FROM passage_questions pq
             JOIN passage_question_sets qs ON qs.id = pq.set_id
             JOIN passages p ON p.id = qs.passage_id
             {}
               AND EXISTS (SELECT 1 FROM passage_attempts a WHERE a.set_id = qs.id AND a.status = 'completed' AND {})",
            SCOPE_WHERE, SOURCE_WHERE
        ))
        .bind(q.passage_id)
        .bind(q.word_book_id)
        .bind(q.set_id)
        .bind(q.mode.as_deref())
        .bind(q.kind.as_deref())
        .bind(q.source.as_deref())
        .fetch_all(self.pool.as_ref())
        .await?;
        Ok(rows
            .iter()
            .map(|r| ScopeQuestionRow {
                question_id: r.get("id"),
                kind: r.get("kind"),
                word: r.get("word"),
            })
            .collect())
    }
}
