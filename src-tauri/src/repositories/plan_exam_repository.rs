//! 学习计划里的模拟考试：study_plan_exams 的唯一 SQL owner（迁移 081）

use crate::error::AppResult;
use crate::types::common::Id;
use sqlx::{Row, SqliteConnection, SqlitePool};
use std::sync::Arc;

/// 一项计划里的模拟考试（带计划名与试卷名）
#[derive(Debug, Clone)]
pub struct PlanExamRow {
    pub id: Id,
    pub plan_id: Id,
    pub plan_name: String,
    pub plan_status: String,
    pub exam_id: Id,
    pub title: String,
    pub exam_status: String,
    pub scheduled_date: String,
    pub attempt_id: Option<Id>,
    pub completed_at: Option<String>,
}

const SELECT: &str = "SELECT pe.id, pe.plan_id, sp.name AS plan_name, sp.unified_status AS plan_status,
        pe.exam_id, e.title, e.status AS exam_status, pe.scheduled_date, pe.attempt_id, pe.completed_at
     FROM study_plan_exams pe
     JOIN study_plans sp ON sp.id = pe.plan_id
     JOIN exams e ON e.id = pe.exam_id";

fn row(r: &sqlx::sqlite::SqliteRow) -> PlanExamRow {
    PlanExamRow {
        id: r.get("id"),
        plan_id: r.get("plan_id"),
        plan_name: r.get("plan_name"),
        plan_status: r.get("plan_status"),
        exam_id: r.get("exam_id"),
        title: r.get("title"),
        exam_status: r.get("exam_status"),
        scheduled_date: r.get("scheduled_date"),
        attempt_id: r.get("attempt_id"),
        completed_at: r.get("completed_at"),
    }
}

pub struct PlanExamRepository {
    pool: Arc<SqlitePool>,
}

impl PlanExamRepository {
    pub fn new(pool: Arc<SqlitePool>) -> Self {
        Self { pool }
    }

    /// 一个计划的模拟考试，按日期
    pub async fn of_plan(&self, plan_id: Id) -> AppResult<Vec<PlanExamRow>> {
        let rows = sqlx::query(&format!(
            "{SELECT} WHERE pe.plan_id = ? ORDER BY pe.scheduled_date, pe.id"
        ))
        .bind(plan_id)
        .fetch_all(self.pool.as_ref())
        .await?;
        Ok(rows.iter().map(row).collect())
    }

    /// 一份试卷在哪些计划里
    pub async fn of_exam(&self, exam_id: Id) -> AppResult<Vec<PlanExamRow>> {
        let rows = sqlx::query(&format!(
            "{SELECT} WHERE pe.exam_id = ? AND sp.deleted_at IS NULL ORDER BY pe.scheduled_date, pe.id"
        ))
        .bind(exam_id)
        .fetch_all(self.pool.as_ref())
        .await?;
        Ok(rows.iter().map(row).collect())
    }

    /// 进行中 / 待开始的计划里、到期（`today` 及以前）还没考的
    pub async fn due(&self, today: &str) -> AppResult<Vec<PlanExamRow>> {
        let rows = sqlx::query(&format!(
            "{SELECT} WHERE sp.unified_status IN ('Pending', 'Active') AND sp.deleted_at IS NULL
               AND pe.completed_at IS NULL AND pe.scheduled_date <= ?
             ORDER BY pe.scheduled_date, pe.id"
        ))
        .bind(today)
        .fetch_all(self.pool.as_ref())
        .await?;
        Ok(rows.iter().map(row).collect())
    }

    /// 加进计划（已有的改日期；已完成的不动）
    pub async fn upsert_conn(
        conn: &mut SqliteConnection,
        plan_id: Id,
        exam_id: Id,
        scheduled_date: &str,
    ) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO study_plan_exams (plan_id, exam_id, scheduled_date, created_at) VALUES (?, ?, ?, ?)
             ON CONFLICT(plan_id, exam_id) DO UPDATE SET scheduled_date = excluded.scheduled_date
             WHERE study_plan_exams.completed_at IS NULL",
        )
        .bind(plan_id)
        .bind(exam_id)
        .bind(scheduled_date)
        .bind(crate::time::now_utc())
        .execute(&mut *conn)
        .await?;
        Ok(())
    }

    /// 计划的结束日不早于最晚的一场模拟考试
    pub async fn extend_end_date_conn(conn: &mut SqliteConnection, plan_id: Id) -> AppResult<()> {
        sqlx::query(
            "UPDATE study_plans SET end_date = (SELECT MAX(scheduled_date) FROM study_plan_exams WHERE plan_id = ?1)
             WHERE id = ?1 AND (end_date IS NULL OR end_date < (SELECT MAX(scheduled_date) FROM study_plan_exams WHERE plan_id = ?1))",
        )
        .bind(plan_id)
        .execute(&mut *conn)
        .await?;
        Ok(())
    }

    pub async fn remove_conn(
        conn: &mut SqliteConnection,
        plan_id: Id,
        exam_id: Id,
    ) -> AppResult<bool> {
        Ok(
            sqlx::query("DELETE FROM study_plan_exams WHERE plan_id = ? AND exam_id = ?")
                .bind(plan_id)
                .bind(exam_id)
                .execute(&mut *conn)
                .await?
                .rows_affected()
                > 0,
        )
    }

    /// 计划里这份试卷还没完成的那项
    pub async fn open_item_conn(
        conn: &mut SqliteConnection,
        plan_id: Id,
        exam_id: Id,
    ) -> AppResult<Option<(Id, Option<String>)>> {
        Ok(sqlx::query_as(
            "SELECT id, completed_at FROM study_plan_exams WHERE plan_id = ? AND exam_id = ?",
        )
        .bind(plan_id)
        .bind(exam_id)
        .fetch_optional(&mut *conn)
        .await?)
    }

    pub async fn mark_completed_conn(
        conn: &mut SqliteConnection,
        item_id: Id,
        attempt_id: Id,
    ) -> AppResult<()> {
        sqlx::query("UPDATE study_plan_exams SET attempt_id = ?, completed_at = ? WHERE id = ?")
            .bind(attempt_id)
            .bind(crate::time::now_utc())
            .bind(item_id)
            .execute(&mut *conn)
            .await?;
        Ok(())
    }

    /// 作答不计入计划（计划已暂停 / 结束，或计划里已经没有这份试卷）：转为自由作答
    pub async fn detach_attempt_conn(conn: &mut SqliteConnection, attempt_id: Id) -> AppResult<()> {
        sqlx::query("UPDATE exam_attempts SET plan_id = NULL WHERE id = ?")
            .bind(attempt_id)
            .execute(&mut *conn)
            .await?;
        Ok(())
    }

    /// 还没结束的计划里用到这份试卷的计划名
    pub async fn unfinished_plans_using_exam(&self, exam_id: Id) -> AppResult<Vec<String>> {
        Ok(sqlx::query_scalar(
            "SELECT DISTINCT sp.name FROM study_plan_exams pe JOIN study_plans sp ON sp.id = pe.plan_id
             WHERE pe.exam_id = ? AND sp.unified_status IN ('Draft', 'Pending', 'Active', 'Paused')
             ORDER BY sp.name",
        )
        .bind(exam_id)
        .fetch_all(self.pool.as_ref())
        .await?)
    }
}
