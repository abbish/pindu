//! 试卷的数据访问：exams / exam_sections / exam_groups / exam_items 的唯一 SQL owner（迁移 081）。
//! 作答（exam_attempts / exam_responses）在 B4 加。

use crate::error::{AppError, AppResult};
use crate::repositories::tag_repository::TagRepository;
use crate::types::common::Id;
use crate::types::exam::{
    AnswerFrom, ExamDirection, ExamGroupDetail, ExamItem, ExamOrigin, ExamScale, ExamSectionDetail,
    ExamSummary, Figure, GroupMaterial, ItemDraft, ItemSource, OutlineGroup, OutlineSection, Skill,
};
use crate::types::material::MaterialKind;
use serde::de::DeserializeOwned;
use serde::Serialize;
use sqlx::sqlite::SqliteRow;
use sqlx::{Row, SqliteConnection, SqlitePool};
use std::sync::Arc;

fn json<T: Serialize>(value: &T) -> AppResult<String> {
    serde_json::to_string(value).map_err(|e| AppError::InternalError(e.to_string()))
}

/// 读出 JSON 列：存进去的都经过校验，读不出来说明数据坏了，报内部错误而不是悄悄换成默认值
fn from_json<T: DeserializeOwned>(raw: &str, what: &str) -> AppResult<T> {
    serde_json::from_str(raw)
        .map_err(|e| AppError::InternalError(format!("试卷数据读不出来（{what}）：{e}")))
}

fn opt_json<T: DeserializeOwned>(raw: Option<String>, what: &str) -> AppResult<Option<T>> {
    raw.map(|r| from_json(&r, what)).transpose()
}

fn skill_from(raw: &str) -> AppResult<Skill> {
    from_json(&format!("\"{raw}\""), "技能")
}

fn skill_str(skill: Skill) -> AppResult<String> {
    Ok(json(&skill)?.trim_matches('"').to_string())
}

/// 材料里引用的短文（存进 passage_id 列，删除短文前据此检查）
fn passage_of(material: &GroupMaterial) -> Option<Id> {
    match material {
        GroupMaterial::Passage { passage_id } => Some(*passage_id),
        _ => None,
    }
}

/// 试卷行（不含结构）
#[derive(Debug, Clone)]
pub struct ExamRow {
    pub id: Id,
    pub title: String,
    pub description: Option<String>,
    pub status: String,
    pub direction: ExamDirection,
    pub understanding: Option<String>,
    pub scale: Option<ExamScale>,
    pub model_name: Option<String>,
    pub source_note: Option<String>,
    pub source_pages: Option<u32>,
    pub created_at: String,
    pub updated_at: String,
}

/// 考过的题组不能删换时给用户看的话
pub const ANSWERED_GROUP: &str = "这一组已经考过（成绩记录里有交过的卷），换掉或删掉这些题会让以前的成绩报告对不上。要换题，先在「成绩记录」里删掉这些成绩，或者用「照这份的结构新建…」另出一份";

const SUMMARY_SELECT: &str = "SELECT e.id, e.title, e.description, e.status, e.direction, e.understanding,
        e.scale, e.model_name, e.origin, e.source_note, e.source_pages, e.created_at, e.updated_at,
        (SELECT COUNT(*) FROM exam_sections s WHERE s.exam_id = e.id) AS section_count,
        (SELECT COUNT(*) FROM exam_groups g JOIN exam_sections s ON s.id = g.section_id
          WHERE s.exam_id = e.id) AS group_count,
        (SELECT COUNT(*) FROM exam_groups g JOIN exam_sections s ON s.id = g.section_id
          WHERE s.exam_id = e.id AND g.status != 'ready') AS pending_groups,
        (SELECT COALESCE(SUM(g.count), 0) FROM exam_groups g JOIN exam_sections s ON s.id = g.section_id
          WHERE s.exam_id = e.id) AS item_count,
        (SELECT COALESCE(SUM(g.count * g.points), 0.0) FROM exam_groups g
          JOIN exam_sections s ON s.id = g.section_id WHERE s.exam_id = e.id) AS total_score,
        e.time_limit_sec
     FROM exams e";

fn row_to_exam(r: &SqliteRow) -> AppResult<ExamRow> {
    Ok(ExamRow {
        id: r.get("id"),
        title: r.get("title"),
        description: r.get("description"),
        status: r.get("status"),
        direction: from_json(&r.get::<String, _>("direction"), "出卷方向")?,
        understanding: r.get("understanding"),
        scale: opt_json(r.get("scale"), "参考分")?,
        model_name: r.get("model_name"),
        source_note: r.get("source_note"),
        source_pages: r.get::<Option<i64>, _>("source_pages").map(|p| p as u32),
        created_at: r.get("created_at"),
        updated_at: r.get("updated_at"),
    })
}

fn row_to_summary(r: &SqliteRow) -> AppResult<(ExamRow, ExamSummary)> {
    let exam = row_to_exam(r)?;
    let summary = ExamSummary {
        id: exam.id,
        title: exam.title.clone(),
        description: exam.description.clone(),
        status: exam.status.clone(),
        origin: ExamOrigin::parse(&r.get::<String, _>("origin")),
        exam_style: exam.direction.exam_style.clone(),
        skills: exam.direction.skills.clone(),
        section_count: r.get("section_count"),
        group_count: r.get("group_count"),
        pending_groups: r.get("pending_groups"),
        item_count: r.get("item_count"),
        total_score: r.get("total_score"),
        // 0 是选了不限时，界面上和没定一样是「不限时」
        time_limit_sec: r.get::<Option<i64>, _>("time_limit_sec").filter(|t| *t > 0),
        tags: Vec::new(),
        created_at: exam.created_at.clone(),
        updated_at: exam.updated_at.clone(),
    };
    Ok((exam, summary))
}

fn row_to_group(r: &SqliteRow) -> AppResult<ExamGroupDetail> {
    let plays: Option<i64> = r.get("plays");
    Ok(ExamGroupDetail {
        group: OutlineGroup {
            id: Some(r.get("id")),
            type_name: r.get("type_name"),
            instructions: r.get("instructions"),
            params: from_json(&r.get::<String, _>("params"), "题组参数")?,
            count: r.get::<i64, _>("count") as u32,
            points: r.get("points"),
            material: from_json(&r.get::<String, _>("material"), "题组材料")?,
            brief: r.get("brief"),
            plays: plays.map(|p| p as u32),
            source_set_id: r.get("source_set_id"),
        },
        status: r.get("status"),
        error: r.get("error"),
        pages: opt_json(r.get("pages"), "题组页码")?.unwrap_or_default(),
        figures: opt_json(r.get("figures"), "题组插图")?.unwrap_or_default(),
        items: Vec::new(),
    })
}

fn row_to_item(r: &SqliteRow) -> AppResult<ExamItem> {
    Ok(ExamItem {
        id: r.get("id"),
        content: from_json(&r.get::<String, _>("content"), "题目内容")?,
        answer: from_json(&r.get::<String, _>("answer"), "答案")?,
        explanation: r.get("explanation"),
        source: ItemSource {
            label: r.get("label"),
            figure: opt_json(r.get("figure"), "题目插图")?,
            answer_from: r
                .get::<Option<String>, _>("answer_from")
                .as_deref()
                .and_then(AnswerFrom::parse),
            doubt: r.get("doubt"),
        },
    })
}

/// 去掉首尾空白，空的当成没有
fn non_empty(s: &Option<String>) -> Option<&str> {
    s.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

pub struct ExamRepository {
    pool: Arc<SqlitePool>,
}

impl ExamRepository {
    pub fn new(pool: Arc<SqlitePool>) -> Self {
        Self { pool }
    }

    pub async fn begin(&self) -> AppResult<sqlx::Transaction<'static, sqlx::Sqlite>> {
        Ok(self.pool.begin().await?)
    }

    // ---------- 试卷 ----------

    pub async fn insert_exam_conn(
        conn: &mut SqliteConnection,
        title: &str,
        description: Option<&str>,
        direction: &ExamDirection,
        scale: Option<&ExamScale>,
    ) -> AppResult<Id> {
        let now = crate::time::now_utc();
        let id = sqlx::query(
            "INSERT INTO exams (title, description, direction, status, scale, created_at, updated_at)
             VALUES (?, ?, ?, 'draft', ?, ?, ?)",
        )
        .bind(title)
        .bind(description)
        .bind(json(direction)?)
        .bind(scale.map(json).transpose()?)
        .bind(&now)
        .bind(&now)
        .execute(&mut *conn)
        .await?
        .last_insert_rowid();
        Ok(id)
    }

    /// 列表（最近改过的在前），带标签
    pub async fn list(&self) -> AppResult<Vec<ExamSummary>> {
        let rows = sqlx::query(&format!(
            "{SUMMARY_SELECT} ORDER BY e.updated_at DESC, e.id DESC"
        ))
        .fetch_all(self.pool.as_ref())
        .await?;
        let mut tags = TagRepository::new(self.pool.clone())
            .tags_of_kind(MaterialKind::Exam)
            .await?;
        rows.iter()
            .map(|r| {
                let (_, mut summary) = row_to_summary(r)?;
                summary.tags = tags.remove(&summary.id).unwrap_or_default();
                Ok(summary)
            })
            .collect()
    }

    /// 试卷行与列表项；不存在返回 None
    pub async fn find(&self, id: Id) -> AppResult<Option<(ExamRow, ExamSummary)>> {
        let row = sqlx::query(&format!("{SUMMARY_SELECT} WHERE e.id = ?"))
            .bind(id)
            .fetch_optional(self.pool.as_ref())
            .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let (exam, mut summary) = row_to_summary(&row)?;
        summary.tags = TagRepository::new(self.pool.clone())
            .tags_of(MaterialKind::Exam, id)
            .await?;
        Ok(Some((exam, summary)))
    }

    /// 部分 → 题组 → 小题，按顺序
    pub async fn structure(&self, exam_id: Id) -> AppResult<Vec<ExamSectionDetail>> {
        let mut conn = self.pool.acquire().await?;
        Self::structure_conn(&mut conn, exam_id).await
    }

    pub async fn structure_conn(
        conn: &mut SqliteConnection,
        exam_id: Id,
    ) -> AppResult<Vec<ExamSectionDetail>> {
        let section_rows = sqlx::query(
            "SELECT id, skill, title, instructions, time_limit_sec, conversion
             FROM exam_sections WHERE exam_id = ? ORDER BY sort_order, id",
        )
        .bind(exam_id)
        .fetch_all(&mut *conn)
        .await?;
        let mut sections = Vec::with_capacity(section_rows.len());
        for r in &section_rows {
            let limit: Option<i64> = r.get("time_limit_sec");
            sections.push(ExamSectionDetail {
                id: r.get("id"),
                skill: skill_from(&r.get::<String, _>("skill"))?,
                title: r.get("title"),
                instructions: r.get("instructions"),
                time_limit_sec: limit.map(|t| t as u32),
                conversion: opt_json(r.get("conversion"), "部分换算")?,
                groups: Vec::new(),
            });
        }
        let group_rows = sqlx::query(
            "SELECT g.id, g.section_id, g.type_name, g.instructions, g.params, g.count, g.points,
                    g.material, g.brief, g.plays, g.source_set_id, g.status, g.error, g.pages, g.figures
             FROM exam_groups g JOIN exam_sections s ON s.id = g.section_id
             WHERE s.exam_id = ? ORDER BY s.sort_order, s.id, g.sort_order, g.id",
        )
        .bind(exam_id)
        .fetch_all(&mut *conn)
        .await?;
        let item_rows = sqlx::query(
            "SELECT i.id, i.group_id, i.content, i.answer, i.explanation,
                    i.label, i.figure, i.answer_from, i.doubt
             FROM exam_items i JOIN exam_groups g ON g.id = i.group_id
             JOIN exam_sections s ON s.id = g.section_id
             WHERE s.exam_id = ? ORDER BY i.group_id, i.sort_order, i.id",
        )
        .bind(exam_id)
        .fetch_all(&mut *conn)
        .await?;
        let mut items: std::collections::HashMap<Id, Vec<ExamItem>> =
            std::collections::HashMap::new();
        for r in &item_rows {
            items
                .entry(r.get("group_id"))
                .or_default()
                .push(row_to_item(r)?);
        }
        for r in &group_rows {
            let section_id: Id = r.get("section_id");
            let mut group = row_to_group(r)?;
            group.items = group
                .group
                .id
                .and_then(|id| items.remove(&id))
                .unwrap_or_default();
            if let Some(section) = sections.iter_mut().find(|s| s.id == section_id) {
                section.groups.push(group);
            }
        }
        Ok(sections)
    }

    pub async fn update_info(
        &self,
        id: Id,
        title: &str,
        description: Option<&str>,
    ) -> AppResult<bool> {
        let n =
            sqlx::query("UPDATE exams SET title = ?, description = ?, updated_at = ? WHERE id = ?")
                .bind(title)
                .bind(description)
                .bind(crate::time::now_utc())
                .bind(id)
                .execute(self.pool.as_ref())
                .await?
                .rows_affected();
        Ok(n > 0)
    }

    /// 改考试时长（秒）；0 = 不限时（学习者选的，NULL 是还没定）
    pub async fn set_time_limit(&self, id: Id, seconds: i64) -> AppResult<()> {
        sqlx::query("UPDATE exams SET time_limit_sec = ? WHERE id = ?")
            .bind(seconds)
            .bind(id)
            .execute(self.pool.as_ref())
            .await?;
        Ok(())
    }

    /// 收到的试卷：有考试时长照用；没有（旧版本发来的）按各部分限时补上
    pub async fn set_time_limit_conn(
        conn: &mut SqliteConnection,
        id: Id,
        seconds: Option<i64>,
    ) -> AppResult<()> {
        match seconds {
            Some(s) => {
                sqlx::query("UPDATE exams SET time_limit_sec = ? WHERE id = ?")
                    .bind(s.max(0))
                    .bind(id)
                    .execute(&mut *conn)
                    .await?;
            }
            None => Self::fill_time_limit_conn(conn, id).await?,
        }
        Ok(())
    }

    /// 还没定考试时长、各部分都有限时（AI 规划或原卷上印着的）：照它们的总和定下
    pub async fn fill_time_limit(&self, id: Id) -> AppResult<()> {
        let mut conn = self.pool.acquire().await?;
        Self::fill_time_limit_conn(&mut conn, id).await
    }

    async fn fill_time_limit_conn(conn: &mut SqliteConnection, id: Id) -> AppResult<()> {
        sqlx::query(
            "UPDATE exams
             SET time_limit_sec = (SELECT SUM(s.time_limit_sec) FROM exam_sections s WHERE s.exam_id = exams.id)
             WHERE id = ? AND time_limit_sec IS NULL
               AND EXISTS (SELECT 1 FROM exam_sections s WHERE s.exam_id = exams.id)
               AND NOT EXISTS (SELECT 1 FROM exam_sections s WHERE s.exam_id = exams.id AND s.time_limit_sec IS NULL)",
        )
        .bind(id)
        .execute(&mut *conn)
        .await?;
        Ok(())
    }

    pub async fn update_direction(&self, id: Id, direction: &ExamDirection) -> AppResult<bool> {
        let n = sqlx::query("UPDATE exams SET direction = ?, updated_at = ? WHERE id = ?")
            .bind(json(direction)?)
            .bind(crate::time::now_utc())
            .bind(id)
            .execute(self.pool.as_ref())
            .await?
            .rows_affected();
        Ok(n > 0)
    }

    pub async fn update_scale_conn(
        conn: &mut SqliteConnection,
        id: Id,
        scale: Option<&ExamScale>,
    ) -> AppResult<()> {
        sqlx::query("UPDATE exams SET scale = ?, updated_at = ? WHERE id = ?")
            .bind(scale.map(json).transpose()?)
            .bind(crate::time::now_utc())
            .bind(id)
            .execute(&mut *conn)
            .await?;
        Ok(())
    }

    /// 按题组状态重算试卷状态：至少一组、全部出好题才是 ready
    pub async fn refresh_status_conn(conn: &mut SqliteConnection, id: Id) -> AppResult<()> {
        sqlx::query(
            "UPDATE exams SET updated_at = ?, status = CASE
                 WHEN EXISTS (SELECT 1 FROM exam_groups g JOIN exam_sections s ON s.id = g.section_id
                              WHERE s.exam_id = exams.id)
                  AND NOT EXISTS (SELECT 1 FROM exam_groups g JOIN exam_sections s ON s.id = g.section_id
                              WHERE s.exam_id = exams.id AND g.status != 'ready')
                 THEN 'ready' ELSE 'draft' END
             WHERE id = ?",
        )
        .bind(crate::time::now_utc())
        .bind(id)
        .execute(&mut *conn)
        .await?;
        Ok(())
    }

    pub async fn delete(&self, id: Id) -> AppResult<bool> {
        let n = sqlx::query("DELETE FROM exams WHERE id = ?")
            .bind(id)
            .execute(self.pool.as_ref())
            .await?
            .rows_affected();
        Ok(n > 0)
    }

    /// 用到某篇短文的试卷名
    pub async fn exams_using_passage(&self, passage_id: Id) -> AppResult<Vec<String>> {
        Ok(sqlx::query_scalar(
            "SELECT DISTINCT e.title FROM exams e JOIN exam_sections s ON s.exam_id = e.id
             JOIN exam_groups g ON g.section_id = s.id WHERE g.passage_id = ? ORDER BY e.title",
        )
        .bind(passage_id)
        .fetch_all(self.pool.as_ref())
        .await?)
    }

    /// 这些短文里存在的（词汇本的练习载体不算短文）
    pub async fn existing_passages(&self, ids: &[Id]) -> AppResult<Vec<Id>> {
        let mut found = Vec::new();
        for id in ids {
            let n: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM passages WHERE id = ? AND word_book_id IS NULL",
            )
            .bind(id)
            .fetch_one(self.pool.as_ref())
            .await?;
            if n > 0 {
                found.push(*id);
            }
        }
        Ok(found)
    }

    /// 这些词汇本里存在且没删除的
    pub async fn existing_books(&self, ids: &[Id]) -> AppResult<Vec<Id>> {
        let mut found = Vec::new();
        for id in ids {
            let n: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM word_books WHERE id = ? AND deleted_at IS NULL",
            )
            .bind(id)
            .fetch_one(self.pool.as_ref())
            .await?;
            if n > 0 {
                found.push(*id);
            }
        }
        Ok(found)
    }

    // ---------- 部分与题组 ----------

    pub async fn insert_section_conn(
        conn: &mut SqliteConnection,
        exam_id: Id,
        sort_order: usize,
        section: &OutlineSection,
    ) -> AppResult<Id> {
        Ok(sqlx::query(
            "INSERT INTO exam_sections (exam_id, sort_order, skill, title, instructions, time_limit_sec, conversion)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(exam_id)
        .bind(sort_order as i64)
        .bind(skill_str(section.skill)?)
        .bind(section.title.trim())
        .bind(section.instructions.as_deref())
        .bind(section.time_limit_sec.map(i64::from))
        .bind(section.conversion.as_ref().map(json).transpose()?)
        .execute(&mut *conn)
        .await?
        .last_insert_rowid())
    }

    pub async fn update_section_conn(
        conn: &mut SqliteConnection,
        id: Id,
        sort_order: usize,
        section: &OutlineSection,
    ) -> AppResult<()> {
        sqlx::query(
            "UPDATE exam_sections SET sort_order = ?, skill = ?, title = ?, instructions = ?,
                 time_limit_sec = ?, conversion = ? WHERE id = ?",
        )
        .bind(sort_order as i64)
        .bind(skill_str(section.skill)?)
        .bind(section.title.trim())
        .bind(section.instructions.as_deref())
        .bind(section.time_limit_sec.map(i64::from))
        .bind(section.conversion.as_ref().map(json).transpose()?)
        .bind(id)
        .execute(&mut *conn)
        .await?;
        Ok(())
    }

    /// 改一部分的标题与说明；返回所在的试卷（这一部分不存在为 None）
    pub async fn update_section_info(
        &self,
        id: Id,
        title: &str,
        instructions: Option<&str>,
    ) -> AppResult<Option<Id>> {
        let mut tx = self.pool.begin().await?;
        let exam_id: Option<Id> =
            sqlx::query_scalar("SELECT exam_id FROM exam_sections WHERE id = ?")
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?;
        if exam_id.is_some() {
            sqlx::query("UPDATE exam_sections SET title = ?, instructions = ? WHERE id = ?")
                .bind(title)
                .bind(instructions)
                .bind(id)
                .execute(&mut *tx)
                .await?;
            sqlx::query("UPDATE exams SET updated_at = ? WHERE id = ?")
                .bind(crate::time::now_utc())
                .bind(exam_id)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(exam_id)
    }

    pub async fn insert_group_conn(
        conn: &mut SqliteConnection,
        section_id: Id,
        sort_order: usize,
        group: &OutlineGroup,
        status: &str,
    ) -> AppResult<Id> {
        Ok(sqlx::query(
            "INSERT INTO exam_groups (section_id, sort_order, type_name, prototype, instructions, params,
                 count, points, material, passage_id, brief, plays, source_set_id, status)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(section_id)
        .bind(sort_order as i64)
        .bind(group.type_name.trim())
        .bind(group.params.prototype().as_str())
        .bind(group.instructions.trim())
        .bind(json(&group.params)?)
        .bind(i64::from(group.count))
        .bind(group.points)
        .bind(json(&group.material)?)
        .bind(passage_of(&group.material))
        .bind(group.brief.as_deref())
        .bind(group.plays.map(i64::from))
        .bind(group.source_set_id)
        .bind(status)
        .execute(&mut *conn)
        .await?
        .last_insert_rowid())
    }

    /// 改题组；`status` 跟着题目是否保留（保留 ready，清掉 pending），清掉出题失败的原因
    pub async fn update_group_conn(
        conn: &mut SqliteConnection,
        id: Id,
        section_id: Id,
        sort_order: usize,
        group: &OutlineGroup,
        status: &str,
    ) -> AppResult<()> {
        sqlx::query(
            "UPDATE exam_groups SET section_id = ?, sort_order = ?, type_name = ?, prototype = ?,
                 instructions = ?, params = ?, count = ?, points = ?, material = ?, passage_id = ?,
                 brief = ?, plays = ?, source_set_id = ?, status = ?, error = NULL
             WHERE id = ?",
        )
        .bind(section_id)
        .bind(sort_order as i64)
        .bind(group.type_name.trim())
        .bind(group.params.prototype().as_str())
        .bind(group.instructions.trim())
        .bind(json(&group.params)?)
        .bind(i64::from(group.count))
        .bind(group.points)
        .bind(json(&group.material)?)
        .bind(passage_of(&group.material))
        .bind(group.brief.as_deref())
        .bind(group.plays.map(i64::from))
        .bind(group.source_set_id)
        .bind(status)
        .bind(id)
        .execute(&mut *conn)
        .await?;
        Ok(())
    }

    /// 这一组的题有没有交过卷的作答（没交卷的不算：交卷时才按当时的题判分）
    pub async fn group_answered_conn(conn: &mut SqliteConnection, group_id: Id) -> AppResult<bool> {
        Ok(sqlx::query_scalar::<_, i64>(
            "SELECT EXISTS (SELECT 1 FROM exam_responses r JOIN exam_items i ON i.id = r.item_id
                            JOIN exam_attempts a ON a.id = r.attempt_id
                            WHERE i.group_id = ? AND a.status != 'in_progress')",
        )
        .bind(group_id)
        .fetch_one(&mut *conn)
        .await?
            != 0)
    }

    /// 考过的题不能删、不能换（删掉会连带删掉作答，以前的成绩报告就对不上了）。
    /// 所有删小题的路径（换题、删题组、改大纲删掉部分或题组）都先经过这里
    pub async fn ensure_group_unanswered_conn(
        conn: &mut SqliteConnection,
        group_id: Id,
    ) -> AppResult<()> {
        if Self::group_answered_conn(conn, group_id).await? {
            return Err(AppError::ValidationError(ANSWERED_GROUP.to_string()));
        }
        Ok(())
    }

    /// 这份试卷有没有作答记录
    /// 这份试卷有没有正在评分（交了卷、写作 / 口语还没评完）的作答
    pub async fn exam_grading(&self, exam_id: Id) -> AppResult<bool> {
        Ok(sqlx::query_scalar::<_, i64>(
            "SELECT EXISTS (SELECT 1 FROM exam_attempts WHERE exam_id = ? AND status = 'submitted')",
        )
        .bind(exam_id)
        .fetch_one(self.pool.as_ref())
        .await?
            != 0)
    }

    pub async fn exam_answered(&self, exam_id: Id) -> AppResult<bool> {
        Ok(sqlx::query_scalar::<_, i64>(
            "SELECT EXISTS (SELECT 1 FROM exam_attempts a JOIN exam_responses r ON r.attempt_id = a.id
                            WHERE a.exam_id = ? AND a.status != 'in_progress')",
        )
        .bind(exam_id)
        .fetch_one(self.pool.as_ref())
        .await?
            != 0)
    }

    /// 删掉这份试卷里不在 `keep` 里的题组（连同小题）
    pub async fn delete_groups_except_conn(
        conn: &mut SqliteConnection,
        exam_id: Id,
        keep: &[Id],
    ) -> AppResult<()> {
        let ids: Vec<Id> = sqlx::query_scalar(
            "SELECT g.id FROM exam_groups g JOIN exam_sections s ON s.id = g.section_id WHERE s.exam_id = ?",
        )
        .bind(exam_id)
        .fetch_all(&mut *conn)
        .await?;
        for id in ids.into_iter().filter(|id| !keep.contains(id)) {
            Self::ensure_group_unanswered_conn(conn, id).await?;
            sqlx::query("DELETE FROM exam_groups WHERE id = ?")
                .bind(id)
                .execute(&mut *conn)
                .await?;
        }
        Ok(())
    }

    /// 删掉这份试卷里不在 `keep` 里的部分（连同题组与小题）
    pub async fn delete_sections_except_conn(
        conn: &mut SqliteConnection,
        exam_id: Id,
        keep: &[Id],
    ) -> AppResult<()> {
        let ids: Vec<Id> = sqlx::query_scalar("SELECT id FROM exam_sections WHERE exam_id = ?")
            .bind(exam_id)
            .fetch_all(&mut *conn)
            .await?;
        for id in ids.into_iter().filter(|id| !keep.contains(id)) {
            let groups: Vec<Id> =
                sqlx::query_scalar("SELECT id FROM exam_groups WHERE section_id = ?")
                    .bind(id)
                    .fetch_all(&mut *conn)
                    .await?;
            for g in groups {
                Self::ensure_group_unanswered_conn(conn, g).await?;
            }
            sqlx::query("DELETE FROM exam_sections WHERE id = ?")
                .bind(id)
                .execute(&mut *conn)
                .await?;
        }
        Ok(())
    }

    /// 删一个题组；返回它所在的试卷与部分（不存在返回 None）
    pub async fn delete_group_conn(
        conn: &mut SqliteConnection,
        group_id: Id,
    ) -> AppResult<Option<(Id, Id)>> {
        let found: Option<(Id, Id)> = sqlx::query_as(
            "SELECT s.exam_id, s.id FROM exam_groups g JOIN exam_sections s ON s.id = g.section_id
             WHERE g.id = ?",
        )
        .bind(group_id)
        .fetch_optional(&mut *conn)
        .await?;
        if found.is_some() {
            Self::ensure_group_unanswered_conn(conn, group_id).await?;
            sqlx::query("DELETE FROM exam_groups WHERE id = ?")
                .bind(group_id)
                .execute(&mut *conn)
                .await?;
        }
        Ok(found)
    }

    /// 部分里还剩几组题
    pub async fn group_count_conn(conn: &mut SqliteConnection, section_id: Id) -> AppResult<i64> {
        Ok(
            sqlx::query_scalar("SELECT COUNT(*) FROM exam_groups WHERE section_id = ?")
                .bind(section_id)
                .fetch_one(&mut *conn)
                .await?,
        )
    }

    pub async fn delete_section_conn(conn: &mut SqliteConnection, section_id: Id) -> AppResult<()> {
        sqlx::query("DELETE FROM exam_sections WHERE id = ?")
            .bind(section_id)
            .execute(&mut *conn)
            .await?;
        Ok(())
    }

    // ---------- 小题 ----------

    /// 换掉一组的全部小题
    pub async fn replace_items_conn(
        conn: &mut SqliteConnection,
        group_id: Id,
        items: &[ItemDraft],
    ) -> AppResult<()> {
        Self::ensure_group_unanswered_conn(conn, group_id).await?;
        sqlx::query("DELETE FROM exam_items WHERE group_id = ?")
            .bind(group_id)
            .execute(&mut *conn)
            .await?;
        for (i, item) in items.iter().enumerate() {
            let s = &item.source;
            sqlx::query(
                "INSERT INTO exam_items (group_id, sort_order, content, answer, explanation,
                     label, figure, answer_from, doubt)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(group_id)
            .bind(i as i64)
            .bind(json(&item.content)?)
            .bind(json(&item.answer)?)
            .bind(item.explanation.as_deref())
            .bind(non_empty(&s.label))
            .bind(s.figure.as_ref().map(json).transpose()?)
            .bind(s.answer_from.map(AnswerFrom::as_str))
            .bind(non_empty(&s.doubt))
            .execute(&mut *conn)
            .await?;
        }
        Ok(())
    }

    /// 照原卷录入：这组在原卷的页码与插图（大纲修改不动它们）
    pub async fn set_group_source_conn(
        conn: &mut SqliteConnection,
        group_id: Id,
        pages: &[u32],
        figures: &[Figure],
    ) -> AppResult<()> {
        sqlx::query("UPDATE exam_groups SET pages = ?, figures = ? WHERE id = ?")
            .bind((!pages.is_empty()).then(|| json(&pages)).transpose()?)
            .bind((!figures.is_empty()).then(|| json(&figures)).transpose()?)
            .bind(group_id)
            .execute(&mut *conn)
            .await?;
        Ok(())
    }

    /// 照原卷录入：这组的插图（学习者在原卷上重新框过）
    pub async fn set_group_figures_conn(
        conn: &mut SqliteConnection,
        group_id: Id,
        figures: &[Figure],
    ) -> AppResult<()> {
        sqlx::query("UPDATE exam_groups SET figures = ? WHERE id = ?")
            .bind((!figures.is_empty()).then(|| json(&figures)).transpose()?)
            .bind(group_id)
            .execute(&mut *conn)
            .await?;
        Ok(())
    }

    /// 改题组的名称、作答说明与每题分值（不动参数与题目）
    pub async fn update_group_info_conn(
        conn: &mut SqliteConnection,
        group_id: Id,
        type_name: &str,
        instructions: &str,
        points: f64,
    ) -> AppResult<()> {
        sqlx::query(
            "UPDATE exam_groups SET type_name = ?, instructions = ?, points = ? WHERE id = ?",
        )
        .bind(type_name)
        .bind(instructions)
        .bind(points)
        .bind(group_id)
        .execute(&mut *conn)
        .await?;
        Ok(())
    }

    /// 题组所在的试卷
    pub async fn group_exam(&self, group_id: Id) -> AppResult<Option<Id>> {
        Ok(sqlx::query_scalar(
            "SELECT s.exam_id FROM exam_groups g JOIN exam_sections s ON s.id = g.section_id
             WHERE g.id = ?",
        )
        .bind(group_id)
        .fetch_optional(self.pool.as_ref())
        .await?)
    }

    /// 照原卷录入：一道题核对过了——清掉待核对，AI 给的答案记为学习者确认过
    pub async fn resolve_item_conn(conn: &mut SqliteConnection, item_id: Id) -> AppResult<()> {
        sqlx::query(
            "UPDATE exam_items SET doubt = NULL,
                 answer_from = CASE WHEN answer_from = 'ai' THEN 'user' ELSE answer_from END
             WHERE id = ?",
        )
        .bind(item_id)
        .execute(&mut *conn)
        .await?;
        Ok(())
    }

    /// 照原卷录入：原卷上这组的题数和第一遍数的不一样时，以照抄的为准
    pub async fn set_group_count_conn(
        conn: &mut SqliteConnection,
        group_id: Id,
        count: u32,
    ) -> AppResult<()> {
        sqlx::query("UPDATE exam_groups SET count = ? WHERE id = ?")
            .bind(i64::from(count))
            .bind(group_id)
            .execute(&mut *conn)
            .await?;
        Ok(())
    }

    /// 照原卷录入：标成录入的试卷，记下录入说明与原卷页数
    pub async fn set_transcribed_conn(
        conn: &mut SqliteConnection,
        exam_id: Id,
        source_note: Option<&str>,
        source_pages: u32,
    ) -> AppResult<()> {
        sqlx::query(
            "UPDATE exams SET origin = 'transcribed', source_note = ?, source_pages = ?, updated_at = ?
             WHERE id = ?",
        )
        .bind(source_note.map(str::trim).filter(|s| !s.is_empty()))
        .bind(i64::from(source_pages))
        .bind(crate::time::now_utc())
        .bind(exam_id)
        .execute(&mut *conn)
        .await?;
        Ok(())
    }

    /// 小题所在的试卷与题组
    pub async fn item_owner(&self, item_id: Id) -> AppResult<Option<(Id, Id)>> {
        Ok(sqlx::query_as(
            "SELECT s.exam_id, g.id FROM exam_items i JOIN exam_groups g ON g.id = i.group_id
             JOIN exam_sections s ON s.id = g.section_id WHERE i.id = ?",
        )
        .bind(item_id)
        .fetch_optional(self.pool.as_ref())
        .await?)
    }

    pub async fn update_item_conn(
        conn: &mut SqliteConnection,
        item_id: Id,
        item: &ItemDraft,
    ) -> AppResult<()> {
        let s = &item.source;
        sqlx::query(
            "UPDATE exam_items SET content = ?, answer = ?, explanation = ?,
                 label = ?, figure = ?, answer_from = ?, doubt = ?
             WHERE id = ?",
        )
        .bind(json(&item.content)?)
        .bind(json(&item.answer)?)
        .bind(item.explanation.as_deref())
        .bind(non_empty(&s.label))
        .bind(s.figure.as_ref().map(json).transpose()?)
        .bind(s.answer_from.map(AnswerFrom::as_str))
        .bind(non_empty(&s.doubt))
        .bind(item_id)
        .execute(&mut *conn)
        .await?;
        Ok(())
    }

    // ---------- AI 规划与出题 ----------

    /// 规划结果：模型的理解、用的模型；`title` 为 Some 时同时改名
    pub async fn set_plan_meta_conn(
        conn: &mut SqliteConnection,
        id: Id,
        understanding: &str,
        model_name: Option<&str>,
        title: Option<&str>,
    ) -> AppResult<()> {
        sqlx::query(
            "UPDATE exams SET understanding = ?, model_name = COALESCE(?, model_name),
                 title = COALESCE(?, title), updated_at = ? WHERE id = ?",
        )
        .bind(understanding)
        .bind(model_name)
        .bind(title)
        .bind(crate::time::now_utc())
        .bind(id)
        .execute(&mut *conn)
        .await?;
        Ok(())
    }

    /// 题组的材料换了（新文章写好后指向短文库里的那篇）
    pub async fn set_group_material_conn(
        conn: &mut SqliteConnection,
        group_id: Id,
        material: &GroupMaterial,
    ) -> AppResult<()> {
        sqlx::query("UPDATE exam_groups SET material = ?, passage_id = ? WHERE id = ?")
            .bind(json(material)?)
            .bind(passage_of(material))
            .bind(group_id)
            .execute(&mut *conn)
            .await?;
        Ok(())
    }

    /// 改题组的参数（版式、词库、共用选项），不动状态与题目
    pub async fn set_group_params_conn(
        conn: &mut SqliteConnection,
        group_id: Id,
        params: &crate::types::exam::GroupParams,
    ) -> AppResult<()> {
        sqlx::query("UPDATE exam_groups SET params = ? WHERE id = ?")
            .bind(json(params)?)
            .bind(group_id)
            .execute(&mut *conn)
            .await?;
        Ok(())
    }

    /// 出好题：参数换成出题时写全的（选项池、版式），状态 ready
    pub async fn set_group_generated_conn(
        conn: &mut SqliteConnection,
        group_id: Id,
        params: &crate::types::exam::GroupParams,
    ) -> AppResult<()> {
        sqlx::query(
            "UPDATE exam_groups SET params = ?, prototype = ?, status = 'ready', error = NULL WHERE id = ?",
        )
        .bind(json(params)?)
        .bind(params.prototype().as_str())
        .bind(group_id)
        .execute(&mut *conn)
        .await?;
        Ok(())
    }

    pub async fn set_group_status_conn(
        conn: &mut SqliteConnection,
        group_id: Id,
        status: &str,
        error: Option<&str>,
    ) -> AppResult<()> {
        sqlx::query("UPDATE exam_groups SET status = ?, error = ? WHERE id = ?")
            .bind(status)
            .bind(error)
            .bind(group_id)
            .execute(&mut *conn)
            .await?;
        Ok(())
    }

    pub async fn set_model_name(&self, id: Id, model_name: &str) -> AppResult<()> {
        sqlx::query("UPDATE exams SET model_name = ? WHERE id = ?")
            .bind(model_name)
            .bind(id)
            .execute(self.pool.as_ref())
            .await?;
        Ok(())
    }

    /// 给模型看的短文摘要：标题、水平、词数、是不是场景片段
    pub async fn passage_summary(&self, id: Id) -> AppResult<Option<(String, String, i64, bool)>> {
        let row = sqlx::query(
            "SELECT p.title, p.level, p.word_count,
                    EXISTS (SELECT 1 FROM video_clips c WHERE c.passage_id = p.id) AS is_clip
             FROM passages p WHERE p.id = ? AND p.word_book_id IS NULL",
        )
        .bind(id)
        .fetch_optional(self.pool.as_ref())
        .await?;
        Ok(row.map(|r| {
            (
                r.get("title"),
                r.get("level"),
                r.get("word_count"),
                r.get::<i64, _>("is_clip") != 0,
            )
        }))
    }

    /// 词汇本的名字与词数（没删除的）
    pub async fn book_summary(&self, id: Id) -> AppResult<Option<(String, i64)>> {
        let row = sqlx::query(
            "SELECT b.title, (SELECT COUNT(*) FROM words w WHERE w.word_book_id = b.id) AS n
             FROM word_books b WHERE b.id = ? AND b.deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(self.pool.as_ref())
        .await?;
        Ok(row.map(|r| (r.get("title"), r.get("n"))))
    }

    /// 词汇本里的词与释义（出题材料），最多 `limit` 个
    pub async fn book_words(&self, id: Id, limit: i64) -> AppResult<Vec<(String, String)>> {
        Ok(sqlx::query_as(
            "SELECT word, meaning FROM words WHERE word_book_id = ? ORDER BY id LIMIT ?",
        )
        .bind(id)
        .bind(limit)
        .fetch_all(self.pool.as_ref())
        .await?)
    }

    /// 一份试卷所有作答的编号（删除试卷时一并删录音）
    pub async fn attempt_ids(&self, exam_id: Id) -> AppResult<Vec<Id>> {
        Ok(
            sqlx::query_scalar("SELECT id FROM exam_attempts WHERE exam_id = ?")
                .bind(exam_id)
                .fetch_all(self.pool.as_ref())
                .await?,
        )
    }
}
