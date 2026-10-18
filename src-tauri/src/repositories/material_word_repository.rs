//! 内部词表「素材里的词」（D69）的数据访问：学习计划从短文 / 场景片段收进来、不在任何词汇本里的词
use crate::error::AppResult;
use crate::types::common::Id;
use crate::types::material::WordCard;
use sqlx::{SqliteConnection, SqlitePool};

/// 内部词表的状态（不在词汇本列表里）与名字
pub const MATERIAL_BOOK_STATUS: &str = "hidden";
pub const MATERIAL_BOOK_TITLE: &str = "素材里的词";

/// 内部词表（没有就建）
pub async fn material_book_conn(conn: &mut SqliteConnection) -> AppResult<Id> {
    let existing: Option<Id> = sqlx::query_scalar(
        "SELECT id FROM word_books WHERE status = ? AND deleted_at IS NULL ORDER BY id LIMIT 1",
    )
    .bind(MATERIAL_BOOK_STATUS)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(id) = existing {
        return Ok(id);
    }
    let now = crate::time::now_utc();
    Ok(sqlx::query(
        "INSERT INTO word_books (title, description, status, created_at, updated_at, last_used)
         VALUES (?, '学习计划从短文和场景片段收进来的词', ?, ?, ?, ?)",
    )
    .bind(MATERIAL_BOOK_TITLE)
    .bind(MATERIAL_BOOK_STATUS)
    .bind(&now)
    .bind(&now)
    .bind(&now)
    .execute(&mut *conn)
    .await?
    .last_insert_rowid())
}

/// 词汇本里同一个词（小写比较）的编号
pub async fn find_in_book_conn(
    conn: &mut SqliteConnection,
    book_id: Id,
    key: &str,
) -> AppResult<Option<Id>> {
    Ok(sqlx::query_scalar(
        "SELECT id FROM words WHERE word_book_id = ? AND LOWER(word) = ? LIMIT 1",
    )
    .bind(book_id)
    .bind(key)
    .fetch_optional(&mut *conn)
    .await?)
}

/// 内部词表里同一个词（小写比较）的编号
pub async fn hidden_ids_by_key(pool: &SqlitePool, key: &str) -> AppResult<Vec<Id>> {
    Ok(sqlx::query_scalar(
        "SELECT w.id FROM words w JOIN word_books b ON b.id = w.word_book_id
         WHERE b.status = ? AND LOWER(w.word) = ?",
    )
    .bind(MATERIAL_BOOK_STATUS)
    .bind(key)
    .fetch_all(pool)
    .await?)
}

/// 照单词卡更新一个词：给了的字段覆盖，空的保留原值；词组的「能否拆开」只在卡片是完整分析结果时（带词组类型）才跟着改
pub async fn apply_card_conn(
    conn: &mut SqliteConnection,
    id: Id,
    card: &WordCard,
) -> AppResult<()> {
    let opt = |s: &str| Some(s.trim().to_string()).filter(|s| !s.is_empty());
    let separable = opt(&card.phrase_type).map(|_| card.separable);
    sqlx::query(
        "UPDATE words SET meaning = COALESCE(?, meaning), ipa = COALESCE(?, ipa),
             syllables = COALESCE(?, syllables), part_of_speech = COALESCE(?, part_of_speech),
             pos_abbreviation = COALESCE(?, pos_abbreviation), pos_chinese = COALESCE(?, pos_chinese),
             phonics_rule = COALESCE(?, phonics_rule), analysis_explanation = COALESCE(?, analysis_explanation),
             phrase_type = COALESCE(?, phrase_type), separable = COALESCE(?, separable),
             updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
         WHERE id = ?",
    )
    .bind(opt(&card.meaning))
    .bind(opt(&card.ipa))
    .bind(opt(&card.syllables))
    .bind(opt(&card.pos_abbreviation))
    .bind(opt(&card.pos_abbreviation))
    .bind(opt(&card.pos_chinese))
    .bind(opt(&card.phonics_rule))
    .bind(opt(&card.analysis_explanation))
    .bind(opt(&card.phrase_type))
    .bind(separable)
    .bind(id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 释义空的词补上释义（已有的不动）
pub async fn fill_meaning_conn(
    conn: &mut SqliteConnection,
    id: Id,
    meaning: &str,
) -> AppResult<()> {
    sqlx::query(
        "UPDATE words SET meaning = ?, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
         WHERE id = ? AND TRIM(COALESCE(meaning, '')) = ''",
    )
    .bind(meaning.trim())
    .bind(id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 这些单词还在（所在词汇本没删）的：单词编号 → 词汇本编号
pub async fn existing_word_books(pool: &SqlitePool, ids: &[Id]) -> AppResult<Vec<(Id, Id)>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    Ok(sqlx::query_as(
        "SELECT w.id, w.word_book_id FROM words w JOIN word_books b ON b.id = w.word_book_id
         WHERE b.deleted_at IS NULL AND w.id IN (SELECT value FROM json_each(?))",
    )
    .bind(serde_json::to_string(ids).unwrap_or_else(|_| "[]".into()))
    .fetch_all(pool)
    .await?)
}
