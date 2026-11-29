//! 对话练习的记录（`dialogue_sessions`，D92）。
//! JSON 列（用词记录、学生的话、卡片、值得记下的词、总结）整体读写：改动由 `services::dialogue` 串行（读 → 改 → `save`）

use crate::error::{AppError, AppResult};
use crate::types::common::Id;
use crate::types::dialogue::{DialogueSession, DialogueTarget};
use sqlx::sqlite::SqliteRow;
use sqlx::{Row, SqlitePool};
use std::sync::Arc;

const COLUMNS: &str =
    "id, kind, ref_id, title, mode, targets, uses, sentences, lines, cards, new_words, summary,
                       active_ms, status, started_at, updated_at, completed_at";

fn json<T: serde::de::DeserializeOwned + Default>(row: &SqliteRow, column: &str) -> T {
    row.get::<Option<String>, _>(column)
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn to_json<T: serde::Serialize>(value: &T) -> AppResult<String> {
    serde_json::to_string(value)
        .map_err(|e| AppError::InternalError(format!("保存对话练习失败：{}", e)))
}

fn session_of(row: &SqliteRow) -> DialogueSession {
    DialogueSession {
        id: row.get("id"),
        kind: row.get("kind"),
        ref_id: row.get("ref_id"),
        title: row.get("title"),
        mode: row.get("mode"),
        targets: json(row, "targets"),
        uses: json(row, "uses"),
        sentences: row.get("sentences"),
        lines: json(row, "lines"),
        cards: json(row, "cards"),
        new_words: json(row, "new_words"),
        summary: row
            .get::<Option<String>, _>("summary")
            .and_then(|s| serde_json::from_str(&s).ok()),
        active_ms: row.get("active_ms"),
        status: row.get("status"),
        started_at: row.get("started_at"),
        updated_at: row.get("updated_at"),
        completed_at: row.get("completed_at"),
    }
}

pub struct DialogueRepository {
    pool: Arc<SqlitePool>,
}

/// 新建一次练习的参数
pub struct NewDialogue<'a> {
    pub id: &'a str,
    pub kind: &'a str,
    pub ref_id: Id,
    pub title: &'a str,
    pub mode: &'a str,
    pub targets: &'a [DialogueTarget],
}

impl DialogueRepository {
    pub fn new(pool: Arc<SqlitePool>) -> Self {
        Self { pool }
    }

    pub async fn insert(&self, new: &NewDialogue<'_>) -> AppResult<()> {
        let now = crate::time::now_utc();
        sqlx::query(
            "INSERT INTO dialogue_sessions (id, kind, ref_id, title, mode, targets, uses, sentences, lines, cards,
                                            new_words, summary, active_ms, status, started_at, updated_at, completed_at)
             VALUES (?, ?, ?, ?, ?, ?, '[]', 0, '[]', '[]', '[]', NULL, 0, 'active', ?, ?, NULL)",
        )
        .bind(new.id)
        .bind(new.kind)
        .bind(new.ref_id)
        .bind(new.title)
        .bind(new.mode)
        .bind(to_json(&new.targets)?)
        .bind(&now)
        .bind(&now)
        .execute(self.pool.as_ref())
        .await?;
        Ok(())
    }

    pub async fn find(&self, id: &str) -> AppResult<Option<DialogueSession>> {
        let row = sqlx::query(&format!(
            "SELECT {} FROM dialogue_sessions WHERE id = ?",
            COLUMNS
        ))
        .bind(id)
        .fetch_optional(self.pool.as_ref())
        .await?;
        Ok(row.as_ref().map(session_of))
    }

    /// 保存练习进行中会变的部分（用词记录、学生的话、卡片、值得记下的词、总结、状态）
    /// 保存时更新 `updated_at`（内存里的这份也跟着改：界面按它判断哪份记录更新）
    pub async fn save(&self, session: &mut DialogueSession) -> AppResult<()> {
        session.updated_at = crate::time::now_utc();
        let result = sqlx::query(
            "UPDATE dialogue_sessions
             SET uses = ?, sentences = ?, lines = ?, cards = ?, new_words = ?, summary = ?,
                 status = ?, completed_at = ?, updated_at = ?
             WHERE id = ?",
        )
        .bind(to_json(&session.uses)?)
        .bind(session.sentences)
        .bind(to_json(&session.lines)?)
        .bind(to_json(&session.cards)?)
        .bind(to_json(&session.new_words)?)
        .bind(session.summary.as_ref().map(to_json).transpose()?)
        .bind(&session.status)
        .bind(&session.completed_at)
        .bind(&session.updated_at)
        .bind(&session.id)
        .execute(self.pool.as_ref())
        .await?;
        if result.rows_affected() == 0 {
            return Err(AppError::NotFound("这次对话练习不存在".to_string()));
        }
        Ok(())
    }

    /// 加上一段有效时长（毫秒，`at` 是交来的时刻）：总数加上，另记一行分段（学习时长按它的日期算，089）；返回练习还在不在
    pub async fn add_time(&self, id: &str, ms: i64, at: &str) -> AppResult<bool> {
        let mut tx = self.pool.begin().await?;
        let result =
            sqlx::query("UPDATE dialogue_sessions SET active_ms = active_ms + ? WHERE id = ?")
                .bind(ms)
                .bind(id)
                .execute(&mut *tx)
                .await?;
        if result.rows_affected() == 0 {
            return Ok(false);
        }
        sqlx::query("INSERT INTO dialogue_time (dialogue_id, at, active_ms) VALUES (?, ?, ?)")
            .bind(id)
            .bind(at)
            .bind(ms)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(true)
    }

    /// 这份素材练过几次（学生说过话的；`except` 是这一次）
    pub async fn count_for(&self, kind: &str, ref_id: Id, except: &str) -> AppResult<i64> {
        Ok(sqlx::query_scalar(
            "SELECT COUNT(*) FROM dialogue_sessions WHERE kind = ? AND ref_id = ? AND id <> ? AND sentences > 0",
        )
        .bind(kind)
        .bind(ref_id)
        .bind(except)
        .fetch_one(self.pool.as_ref())
        .await?)
    }

    /// 删掉一次练习（开场没发出去时撤回刚插入的记录）
    pub async fn delete(&self, id: &str) -> AppResult<()> {
        sqlx::query("DELETE FROM dialogue_sessions WHERE id = ?")
            .bind(id)
            .execute(self.pool.as_ref())
            .await?;
        Ok(())
    }

    /// 这份素材最近几次练习（学生说过话的，新的在前；`except` 是这一次）
    pub async fn recent_for(
        &self,
        kind: &str,
        ref_id: Id,
        except: &str,
        limit: i64,
    ) -> AppResult<Vec<DialogueSession>> {
        let rows = sqlx::query(&format!(
            "SELECT {} FROM dialogue_sessions
             WHERE kind = ? AND ref_id = ? AND id <> ? AND sentences > 0
             ORDER BY started_at DESC LIMIT ?",
            COLUMNS
        ))
        .bind(kind)
        .bind(ref_id)
        .bind(except)
        .bind(limit)
        .fetch_all(self.pool.as_ref())
        .await?;
        Ok(rows.iter().map(session_of).collect())
    }

    /// 最近的对话练习（学生说过话的，新的在前；`kind` 为空时不限素材种类）
    pub async fn recent(&self, kind: Option<&str>, limit: i64) -> AppResult<Vec<DialogueSession>> {
        let rows = sqlx::query(&format!(
            "SELECT {} FROM dialogue_sessions
             WHERE sentences > 0 AND (?1 IS NULL OR kind = ?1)
             ORDER BY started_at DESC LIMIT ?2",
            COLUMNS
        ))
        .bind(kind)
        .bind(limit)
        .fetch_all(self.pool.as_ref())
        .await?;
        Ok(rows.iter().map(session_of).collect())
    }
}
