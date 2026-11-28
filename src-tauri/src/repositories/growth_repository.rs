//! 学习成长（首页「我的词汇量」与进步，D87）的数据访问。
//!
//! `word_progress` 按单词（小写、去空白）记第一次学过 / 第一次学会的本地日期，只增不减：
//! 练习完成更新记忆等级时记下（`srs::apply_session_results`），点「我已掌握」跳过的只记学过。

use crate::error::AppResult;
use crate::repositories::practice_metrics::ACTIVITY_CTE;
use crate::types::Id;
use sqlx::{Row, SqliteConnection, SqlitePool};
use std::sync::Arc;

/// 读完 / 听完一篇的每一次：阅读、听力题组做完（计划里与自由练习），只朗读的计划任务读完。列 passage_id, at（UTC）
const READING_DONE_CTE: &str = "done AS (
    SELECT passage_id, completed_at AS at FROM passage_attempts
    WHERE status = 'completed' AND completed_at IS NOT NULL AND mode IN ('reading', 'listening')
    UNION ALL
    SELECT passage_id, completed_at FROM study_plan_passages
    WHERE completed_at IS NOT NULL AND attempt_id IS NULL
)";

/// 一次完成的题组练习（找进步用）
pub struct GrowthAttemptRow {
    pub set_id: Id,
    pub set_name: String,
    pub mode: String,
    pub passage_id: Id,
    pub material_title: String,
    pub word_book_id: Option<Id>,
    pub objective_correct: i64,
    pub objective_total: i64,
    pub open_score: Option<i64>,
    pub open_total: Option<i64>,
    pub completed_at: String,
}

pub struct GrowthRepository {
    pool: Arc<SqlitePool>,
}

impl GrowthRepository {
    pub fn new(pool: Arc<SqlitePool>) -> Self {
        Self { pool }
    }

    /// 记下一个计划单词的成长：没有记录时记学过；`mastered` 时补上第一次学会的日期（已有的不改）
    pub async fn record_conn(
        conn: &mut SqliteConnection,
        word_id: Id,
        today: &str,
        mastered: bool,
    ) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO word_progress (word_key, learned_date, mastered_date)
             SELECT LOWER(TRIM(word)), ?1, CASE WHEN ?2 THEN ?1 END FROM words
             WHERE id = ?3 AND TRIM(word) != ''
             ON CONFLICT(word_key) DO UPDATE SET
                 mastered_date = COALESCE(word_progress.mastered_date, excluded.mastered_date)",
        )
        .bind(today)
        .bind(mastered)
        .bind(word_id)
        .execute(&mut *conn)
        .await?;
        Ok(())
    }

    /// 点「我已掌握」跳过的词：只记学过（不算学会）
    pub async fn record_known_conn(
        conn: &mut SqliteConnection,
        word_ids: &[Id],
        today: &str,
    ) -> AppResult<()> {
        sqlx::query(
            "INSERT OR IGNORE INTO word_progress (word_key, learned_date)
             SELECT LOWER(TRIM(word)), ?1 FROM words
             WHERE id IN (SELECT value FROM json_each(?2)) AND TRIM(word) != ''",
        )
        .bind(today)
        .bind(serde_json::to_string(word_ids).unwrap_or_else(|_| "[]".into()))
        .execute(&mut *conn)
        .await?;
        Ok(())
    }

    /// 每个词第一次学过（拼写练过 / 点了「我已掌握」）与第一次学会的本地日期
    pub async fn word_progress(&self) -> AppResult<Vec<(String, String, Option<String>)>> {
        let rows = sqlx::query("SELECT word_key, learned_date, mastered_date FROM word_progress")
            .fetch_all(self.pool.as_ref())
            .await?;
        Ok(rows
            .iter()
            .map(|r| {
                (
                    r.get("word_key"),
                    r.get("learned_date"),
                    r.get("mastered_date"),
                )
            })
            .collect())
    }

    /// 每天的学习时长（毫秒）：学习活动（计划里的单词拼读、短文、只朗读、模拟考试）、素材上自由做的题组与模拟考试（交了卷的）、
    /// 对话练习（有效时长记在开始那天，D92）。
    /// 有时长记录的日期就是学过的日子（连续学习、学了几天都按它）
    pub async fn daily_time(&self) -> AppResult<Vec<(String, i64)>> {
        let rows = sqlx::query(&format!(
            "WITH {},
             all_time AS (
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
                 SELECT started_at, active_ms FROM dialogue_sessions WHERE active_ms > 0
             )
             SELECT DATE(at, 'localtime') AS d, COALESCE(SUM(active_ms), 0) AS ms
             FROM all_time WHERE at IS NOT NULL GROUP BY d ORDER BY d",
            ACTIVITY_CTE
        ))
        .fetch_all(self.pool.as_ref())
        .await?;
        Ok(rows.iter().map(|r| (r.get("d"), r.get("ms"))).collect())
    }

    /// 读完 / 听完的短文与场景片段（阅读、听力题组做完，或只朗读的任务读完）：每一次 (本地日期, 短文, 词数)
    pub async fn reading_completions(&self) -> AppResult<Vec<(String, Id, i64)>> {
        let rows = sqlx::query(&format!(
            "WITH {}
             SELECT DATE(d.at, 'localtime') AS d, d.passage_id, p.word_count
             FROM done d JOIN passages p ON p.id = d.passage_id
             ORDER BY d.at",
            READING_DONE_CTE
        ))
        .fetch_all(self.pool.as_ref())
        .await?;
        Ok(rows
            .iter()
            .map(|r| (r.get("d"), r.get("passage_id"), r.get("word_count")))
            .collect())
    }

    /// 读完的短文里的重点词（见过）：(小写词, 第一次读完的本地日期)
    pub async fn seen_words(&self) -> AppResult<Vec<(String, String)>> {
        let rows = sqlx::query(&format!(
            "WITH {}
             SELECT LOWER(TRIM(pw.word)) AS w, MIN(DATE(d.at, 'localtime')) AS d
             FROM passage_words pw JOIN done d ON d.passage_id = pw.passage_id
             WHERE pw.key = 1 AND TRIM(pw.word) != ''
             GROUP BY w",
            READING_DONE_CTE
        ))
        .fetch_all(self.pool.as_ref())
        .await?;
        Ok(rows.iter().map(|r| (r.get("w"), r.get("d"))).collect())
    }

    /// 全部完成的题组练习（按题组、完成先后）
    pub async fn completed_attempts(&self) -> AppResult<Vec<GrowthAttemptRow>> {
        let rows = sqlx::query(
            "SELECT a.set_id, qs.name AS set_name, qs.mode, a.passage_id,
                    COALESCE(wb.title, p.title) AS material_title, p.word_book_id,
                    a.objective_correct, a.objective_total, a.open_score, a.open_total, a.completed_at
             FROM passage_attempts a
             JOIN passage_question_sets qs ON qs.id = a.set_id
             JOIN passages p ON p.id = a.passage_id
             LEFT JOIN word_books wb ON wb.id = p.word_book_id
             WHERE a.status = 'completed' AND a.completed_at IS NOT NULL
             ORDER BY a.set_id, a.completed_at, a.id",
        )
        .fetch_all(self.pool.as_ref())
        .await?;
        Ok(rows
            .iter()
            .map(|r| GrowthAttemptRow {
                set_id: r.get("set_id"),
                set_name: r.get("set_name"),
                mode: r.get("mode"),
                passage_id: r.get("passage_id"),
                material_title: r.get("material_title"),
                word_book_id: r.get("word_book_id"),
                objective_correct: r.get("objective_correct"),
                objective_total: r.get("objective_total"),
                open_score: r.get("open_score"),
                open_total: r.get("open_total"),
                completed_at: r.get("completed_at"),
            })
            .collect())
    }

    /// 曾经写错（某次首次作答写错）、现在已经学会的词数
    pub async fn corrected_words(&self) -> AppResult<i64> {
        Ok(sqlx::query_scalar(
            "SELECT COUNT(*) FROM word_progress wp
             WHERE wp.mastered_date IS NOT NULL
               AND EXISTS (SELECT 1 FROM word_practice_records r JOIN words w ON w.id = r.word_id
                           WHERE LOWER(TRIM(w.word)) = wp.word_key
                             AND r.kind = 'learn' AND r.is_correct = 0)",
        )
        .fetch_one(self.pool.as_ref())
        .await?)
    }

    /// 读得好的跟读：`min_score` 分以上，同一句同一天只算一次；每一条的本地日期（先后排好）
    pub async fn good_readings(&self, min_score: i64) -> AppResult<Vec<String>> {
        Ok(sqlx::query_scalar(
            "SELECT d FROM (
                 SELECT DATE(created_at, 'localtime') AS d, LOWER(TRIM(text)) AS t
                 FROM pronunciation_attempts WHERE score >= ?
                 GROUP BY d, t
             ) ORDER BY d",
        )
        .bind(min_score)
        .fetch_all(self.pool.as_ref())
        .await?)
    }

    /// 算数的对话练习（D92）：学生说了至少 `min_sentences` 句、用上了练习词汇；同一份素材同一天只算一次。返回本地日期
    pub async fn counted_dialogues(&self, min_sentences: i64) -> AppResult<Vec<String>> {
        Ok(sqlx::query_scalar(
            "SELECT d FROM (
                 SELECT DATE(started_at, 'localtime') AS d, kind, ref_id
                 FROM dialogue_sessions
                 WHERE sentences >= ? AND json_array_length(uses) > 0
                 GROUP BY d, kind, ref_id
             ) ORDER BY d",
        )
        .bind(min_sentences)
        .fetch_all(self.pool.as_ref())
        .await?)
    }

    // ==================== 徽章（D88） ====================

    /// 得到过的徽章：(编号, 得到的日期, 看过没有)
    pub async fn earned_badges(&self) -> AppResult<Vec<(String, String, bool)>> {
        let rows = sqlx::query(
            "SELECT badge_id, earned_date, seen_at IS NOT NULL AS seen FROM badges_earned",
        )
        .fetch_all(self.pool.as_ref())
        .await?;
        Ok(rows
            .iter()
            .map(|r| (r.get("badge_id"), r.get("earned_date"), r.get("seen")))
            .collect())
    }

    /// 记下新得到的徽章（已有的不改）
    pub async fn add_earned(&self, earned: &[(String, String)]) -> AppResult<()> {
        let mut tx = self.pool.begin().await?;
        for (id, date) in earned {
            sqlx::query(
                "INSERT OR IGNORE INTO badges_earned (badge_id, earned_date) VALUES (?, ?)",
            )
            .bind(id)
            .bind(date)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// 看过了：不再算「新得到」
    pub async fn mark_seen(&self, ids: &[String]) -> AppResult<u64> {
        Ok(sqlx::query(
            "UPDATE badges_earned SET seen_at = ?1
             WHERE seen_at IS NULL AND badge_id IN (SELECT value FROM json_each(?2))",
        )
        .bind(crate::time::now_utc())
        .bind(serde_json::to_string(ids).unwrap_or_else(|_| "[]".into()))
        .execute(self.pool.as_ref())
        .await?
        .rows_affected())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 自己考的模拟考试（交了卷的）计入学习时长；没交卷的不算
    #[tokio::test]
    async fn daily_time_counts_submitted_free_exams() {
        let pool = crate::test_support::memory_pool().await;
        let at = "2026-11-20T02:00:00.000Z";
        sqlx::query(
            "INSERT INTO exams (id, title, created_at, updated_at) VALUES (1, '四级', ?1, ?1)",
        )
        .bind(at)
        .execute(pool.as_ref())
        .await
        .unwrap();
        for (status, submitted) in [("graded", Some(at)), ("in_progress", None)] {
            sqlx::query(
                "INSERT INTO exam_attempts (exam_id, status, section_elapsed, started_at, submitted_at)
                 VALUES (1, ?1, '{\"1\": 600000, \"2\": 300000}', ?2, ?3)",
            )
            .bind(status)
            .bind(at)
            .bind(submitted)
            .execute(pool.as_ref())
            .await
            .unwrap();
        }
        let time = GrowthRepository::new(pool).daily_time().await.unwrap();
        assert_eq!(time.len(), 1, "{time:?}");
        assert_eq!(time[0].1, 900_000);
    }
}
