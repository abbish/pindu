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

    /// 按一个计划现有的学习进度补上成长记录（局域网导入带进度的计划，D93），只增不减：
    /// 学过取计划里最早一次完成的练习（没有时取最后练习日、跳过的日期、今天），学会取已到掌握且不是跳过的词的最后练习日；
    /// 已有的记录只会把日期往前提，学会过的不会去掉
    pub async fn record_plan_conn(
        conn: &mut SqliteConnection,
        plan_id: Id,
        today: &str,
    ) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO word_progress (word_key, learned_date, mastered_date)
             SELECT word_key, MIN(learned), MIN(mastered) FROM (
                 SELECT LOWER(TRIM(w.word)) AS word_key,
                        COALESCE(
                            (SELECT MIN(DATE(r.created_at, 'localtime'))
                             FROM word_practice_records r
                             JOIN practice_sessions ps ON ps.id = r.session_id
                             WHERE r.word_id = spw.word_id AND ps.plan_id = spw.plan_id AND ps.completed = 1),
                            spw.srs_last, DATE(spw.known_at, 'localtime'), ?2) AS learned,
                        CASE WHEN spw.srs_box >= 4 AND spw.known_at IS NULL
                             THEN COALESCE(spw.srs_last, ?2) END AS mastered
                 FROM study_plan_words spw
                 JOIN words w ON w.id = spw.word_id
                 WHERE spw.plan_id = ?1 AND (spw.srs_box >= 1 OR spw.known_at IS NOT NULL) AND TRIM(w.word) != ''
             )
             GROUP BY word_key
             ON CONFLICT(word_key) DO UPDATE SET
                 learned_date = MIN(word_progress.learned_date, excluded.learned_date),
                 mastered_date = CASE
                     WHEN word_progress.mastered_date IS NULL THEN excluded.mastered_date
                     WHEN excluded.mastered_date IS NULL THEN word_progress.mastered_date
                     ELSE MIN(word_progress.mastered_date, excluded.mastered_date) END",
        )
        .bind(plan_id)
        .bind(today)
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

    /// 每天的学习时长（毫秒），只增不减（删掉、清零的记录从 `growth_archive` 补上）：学习活动（计划里的单词拼读、短文、只朗读、模拟考试）、素材上自由做的题组与模拟考试（交了卷的）、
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
                 -- 对话练习按每一段交来的时刻记（089）：跨过午夜的通话、第二天补的小结各记各的那天
                 SELECT at, active_ms FROM dialogue_time
                 UNION ALL
                 -- 已删除 / 清零的记录留下的时长（087，D93）：原记录已经不在，不会重复
                 SELECT at, active_ms FROM growth_archive WHERE active_ms > 0
             )
             SELECT DATE(at, 'localtime') AS d, COALESCE(SUM(active_ms), 0) AS ms
             FROM all_time WHERE at IS NOT NULL GROUP BY d ORDER BY d",
            ACTIVITY_CTE
        ))
        .fetch_all(self.pool.as_ref())
        .await?;
        Ok(rows.iter().map(|r| (r.get("d"), r.get("ms"))).collect())
    }

    /// 读完 / 听完的短文与场景片段（阅读、听力题组做完，或只朗读的任务读完）：每一次 (本地日期, 短文, 词数)；
    /// 记录删掉以后从 `growth_archive` 补上（D93）
    pub async fn reading_completions(&self) -> AppResult<Vec<(String, Id, i64)>> {
        let rows = sqlx::query(&format!(
            "WITH {},
             all_done AS (
                 SELECT d.at, d.passage_id, p.word_count FROM done d JOIN passages p ON p.id = d.passage_id
                 UNION ALL
                 SELECT at, passage_id, word_count FROM growth_archive WHERE passage_id IS NOT NULL
             )
             SELECT DATE(at, 'localtime') AS d, passage_id, word_count FROM all_done
             ORDER BY at",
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

    /// 已删除的题组作答的成绩（D93）：(题组, 百分比, 完成时刻 UTC)；开放题还没评出分数的不在里面
    pub async fn archived_scores(&self) -> AppResult<Vec<(Id, f64, String)>> {
        let rows = sqlx::query(
            "SELECT set_id, score_pct, at FROM growth_archive
             WHERE source = 'passage_attempt' AND set_id IS NOT NULL AND score_pct IS NOT NULL
             ORDER BY at",
        )
        .fetch_all(self.pool.as_ref())
        .await?;
        Ok(rows
            .iter()
            .map(|r| (r.get("set_id"), r.get("score_pct"), r.get("at")))
            .collect())
    }

    /// 曾经写错（某次首次作答写错）、现在已经学会的词数。
    /// 先按单词 id 收出写错过的词，再换成单词（小写）去重，最后与 word_progress 按主键关联（不逐行做相关子查询）
    pub async fn corrected_words(&self) -> AppResult<i64> {
        Ok(sqlx::query_scalar(
            "WITH wrong AS (
                 SELECT DISTINCT LOWER(TRIM(w.word)) AS word_key
                 FROM (SELECT DISTINCT word_id FROM word_practice_records
                       WHERE kind = 'learn' AND is_correct = 0) r
                 JOIN words w ON w.id = r.word_id
             )
             SELECT COUNT(*) FROM wrong
             JOIN word_progress wp ON wp.word_key = wrong.word_key
             WHERE wp.mastered_date IS NOT NULL",
        )
        .fetch_one(self.pool.as_ref())
        .await?)
    }

    /// 读得好的跟读：`min_score` 分以上，同一句同一天只算一次；每一条的本地日期（先后排好）。
    /// 重新学习、删计划时删掉的跟读从 `growth_archive` 补上（D93）
    pub async fn good_readings(&self, min_score: i64) -> AppResult<Vec<String>> {
        Ok(sqlx::query_scalar(
            "SELECT d FROM (
                 SELECT DATE(at, 'localtime') AS d, t FROM (
                     SELECT created_at AS at, LOWER(TRIM(text)) AS t
                     FROM pronunciation_attempts WHERE score >= ?1
                     UNION ALL
                     SELECT at, reading_text FROM growth_archive
                     WHERE source = 'pronunciation' AND reading_score >= ?1
                 )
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
                 SELECT DATE(at, 'localtime') AS d, material FROM (
                     SELECT started_at AS at, kind || ':' || ref_id AS material
                     FROM dialogue_sessions
                     WHERE sentences >= ?1 AND json_array_length(uses) > 0
                     UNION ALL
                     -- 删掉的对话练习（D93）
                     SELECT at, dialogue_ref FROM growth_archive
                     WHERE source = 'dialogue' AND dialogue_sentences >= ?1 AND dialogue_uses > 0
                 )
                 GROUP BY d, material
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

    /// 累计数（首页与徽章）：(学习时长, 学过的天数, 读过的英文, 读完的篇数, 认识的词, 跟读徽章, 高分徽章)
    async fn totals(pool: &Arc<SqlitePool>) -> (i64, i64, i64, i64, i64, i64, i64) {
        use crate::services::badges::{series, GOOD_READING};
        use crate::services::growth::{build, GrowthService};
        let input = GrowthService::new(pool.clone()).input().await.unwrap();
        let g = build(&input, crate::time::parse_date("2026-11-27").unwrap());
        let readings = GrowthRepository::new(pool.clone())
            .good_readings(GOOD_READING)
            .await
            .unwrap();
        let all = series(&input, &readings);
        let sum = |id: &str| all[id].iter().map(|(_, n)| n).sum::<i64>();
        (
            g.total_active_ms,
            g.study_days,
            g.words_read,
            g.passages_read,
            g.known,
            sum("speak"),
            sum("score"),
        )
    }

    /// 种子：计划里一次单词拼读（10 分钟）、短文 501（100 词）的阅读题组作答（计划任务 T1 用它完成，5 分钟，9/10）、
    /// 只朗读的任务 T2（2 分钟）、自由做的词汇理解题（答对 zebra，1 分钟，先开始再交卷）、一次 90 分的跟读
    async fn seed_learning(pool: &Arc<SqlitePool>) -> i64 {
        let fx = crate::test_support::seed_schedule(pool, 1).await;
        let plan = fx.plan_id;
        let sql = format!(
            "INSERT INTO practice_sessions (id, plan_id, schedule_id, schedule_date, start_time, end_time, active_time, completed, created_at, updated_at)
             VALUES ('ps1', {plan}, {sid}, '2026-11-20', '2026-11-20T01:50:00.000Z', '2026-11-20T02:00:00.000Z', 600000, 1, '2026-11-20T01:50:00.000Z', '2026-11-20T02:00:00.000Z');
             INSERT INTO passages (id, title, sentences, target_words, level, word_count, created_at, updated_at)
             VALUES (501, 'Zoo', '[]', '[]', 'a1', 100, '2026-11-01T00:00:00.000Z', '2026-11-01T00:00:00.000Z');
             INSERT INTO passage_question_sets (id, passage_id, name, spec, mode, created_at)
             VALUES (601, 501, '阅读', '{{}}', 'reading', '2026-11-01T00:00:00.000Z'),
                    (602, 501, '词汇', '{{}}', 'vocab', '2026-11-01T00:00:00.000Z');
             INSERT INTO passage_questions (id, set_id, sort_order, kind, stem, word)
             VALUES (701, 601, 0, 'choice', 'Q', NULL), (702, 602, 0, 'vocab_choice', 'Q', 'Zebra');
             INSERT INTO passage_attempts (id, set_id, passage_id, plan_id, mode, status, answers, objective_correct, objective_total,
                                           active_time, started_at, completed_at)
             VALUES (801, 601, 501, {plan}, 'reading', 'completed', '{{}}', 9, 10, 300000, '2026-11-21T01:55:00.000Z', '2026-11-21T02:00:00.000Z');
             INSERT INTO study_plan_passages (id, plan_id, passage_id, set_id, mode, sort_order, scheduled_date, completed_at, attempt_id, read_ms, created_at)
             VALUES (901, {plan}, 501, 601, 'reading', 0, '2026-11-21', '2026-11-21T02:00:01.000Z', 801, 0, '2026-11-01T00:00:00.000Z'),
                    (902, {plan}, 501, NULL, 'reading', 1, '2026-11-22', '2026-11-22T02:00:00.000Z', NULL, 120000, '2026-11-01T00:00:00.000Z');
             INSERT INTO passage_attempts (id, set_id, passage_id, plan_id, mode, status, active_time, started_at)
             VALUES (802, 602, 501, NULL, 'vocab', 'in_progress', 60000, '2026-11-23T01:59:00.000Z');
             UPDATE passage_attempts SET status = 'completed', completed_at = '2026-11-23T02:00:00.000Z', objective_correct = 1,
                    objective_total = 1, answers = '{{\"questionResults\": [{{\"questionId\": 702, \"given\": \"a\", \"correct\": true}}]}}'
             WHERE id = 802;
             INSERT INTO pronunciation_attempts (plan_id, source, text, score, detail, created_at)
             VALUES ({plan}, 'sentence', 'Hello there', 90, '{{}}', '2026-11-22T03:00:00.000Z');",
            sid = fx.schedule_id
        );
        sqlx::raw_sql(&sql).execute(pool.as_ref()).await.unwrap();
        plan
    }

    async fn restart(pool: &Arc<SqlitePool>, plan: i64) {
        let repo = crate::repositories::study_plan_repository::StudyPlanRepository::new(
            pool.clone(),
            crate::test_support::test_logger(),
        );
        let mut tx = pool.begin().await.unwrap();
        repo.clear_practice_data_conn(&mut tx, plan).await.unwrap();
        tx.commit().await.unwrap();
    }

    async fn exec(pool: &Arc<SqlitePool>, sql: &str) {
        sqlx::raw_sql(sql).execute(pool.as_ref()).await.unwrap();
    }

    /// 重新学习、删作答、删短文、删计划之后，首页与徽章的累计数都不倒退；同一件事不会算两次（D93）
    #[tokio::test]
    async fn totals_never_go_back_and_never_count_twice() {
        let pool = crate::test_support::memory_pool().await;
        let plan = seed_learning(&pool).await;
        // 10 + 5 + 2 + 1 分钟；4 天；读完两次（作答 801、只朗读 902）同一篇；zebra 答对过；跟读 1 句；高分 2 套（阅读 90%、词汇 100%）
        let base = (1_080_000, 4, 200, 1, 1, 1, 2);
        assert_eq!(totals(&pool).await, base);

        // 重新学习：单词练习会话、只朗读的时长、跟读都被删 / 清零
        restart(&pool, plan).await;
        assert_eq!(totals(&pool).await, base, "重新学习后");
        restart(&pool, plan).await;
        assert_eq!(totals(&pool).await, base, "再重新学习一次也不重复计算");

        // 重新学习后又读完一次：这是新的一次，加上
        exec(
            &pool,
            "UPDATE study_plan_passages SET completed_at = '2026-11-24T02:00:00.000Z', read_ms = 60000 WHERE id = 902",
        )
        .await;
        let base = (1_140_000, 5, 300, 1, 1, 1, 2);
        assert_eq!(totals(&pool).await, base);

        exec(&pool, "DELETE FROM passage_attempts WHERE id = 801").await;
        assert_eq!(totals(&pool).await, base, "删作答后");
        exec(&pool, "DELETE FROM passages WHERE id = 501").await;
        assert_eq!(totals(&pool).await, base, "删短文后");
        exec(&pool, &format!("DELETE FROM study_plans WHERE id = {plan}")).await;
        assert_eq!(totals(&pool).await, base, "删计划后");
    }

    /// 计划任务用作答完成的：删了作答，读完算在任务上（任务还在）；再删计划，读完也只算一次
    #[tokio::test]
    async fn attempt_of_a_plan_task_counts_once() {
        let pool = crate::test_support::memory_pool().await;
        let plan = seed_learning(&pool).await;
        let base = totals(&pool).await;
        exec(&pool, "DELETE FROM passage_attempts WHERE id = 801").await;
        assert_eq!(totals(&pool).await, base, "删作答后");
        exec(&pool, &format!("DELETE FROM study_plans WHERE id = {plan}")).await;
        assert_eq!(totals(&pool).await, base, "删计划后");
        // 直接删短文（计划任务、作答一起级联删）同样只算一次
        let pool = crate::test_support::memory_pool().await;
        seed_learning(&pool).await;
        exec(&pool, "DELETE FROM passages WHERE id = 501").await;
        assert_eq!(totals(&pool).await, base, "删短文后");
    }

    /// 词汇理解题答对的词交卷时就记进 word_progress，删了题组也还认识
    #[tokio::test]
    async fn vocab_words_are_kept_in_word_progress() {
        let pool = crate::test_support::memory_pool().await;
        seed_learning(&pool).await;
        let progress = GrowthRepository::new(pool.clone())
            .word_progress()
            .await
            .unwrap();
        assert_eq!(progress.len(), 1);
        assert_eq!(progress[0].0, "zebra");
        assert_eq!(progress[0].2, None, "词汇题答对只算认识，不算会写");
    }

    /// 以后重建这些表会丢掉触发器：在这里发现
    #[tokio::test]
    async fn archive_triggers_exist() {
        let pool = crate::test_support::memory_pool().await;
        let names: Vec<String> =
            sqlx::query_scalar("SELECT name FROM sqlite_master WHERE type = 'trigger'")
                .fetch_all(pool.as_ref())
                .await
                .unwrap();
        for t in [
            "growth_archive_practice_session",
            "growth_archive_passage_attempt",
            "growth_archive_plan_passage",
            "growth_archive_plan_passage_reset",
            "growth_archive_passage",
            "growth_archive_pronunciation",
            "growth_archive_exam_attempt",
            "growth_archive_dialogue",
            "growth_archive_dialogue_time",
            "word_progress_vocab_completed",
            "word_progress_vocab_inserted",
        ] {
            assert!(names.iter().any(|n| n == t), "缺少触发器 {t}");
        }
    }

    /// 带进度的计划（局域网导入）按进度补上成长记录：只增不减
    #[tokio::test]
    async fn plan_progress_is_recorded_once_and_only_grows() {
        let pool = crate::test_support::memory_pool().await;
        let fx = crate::test_support::seed_schedule(&pool, 2).await;
        for (w, srs_box, last) in [
            (fx.word_ids[0], 4, "2026-11-10"),
            (fx.word_ids[1], 1, "2026-11-12"),
        ] {
            sqlx::query("INSERT INTO study_plan_words (plan_id, word_id, srs_box, srs_last) VALUES (?, ?, ?, ?)")
                .bind(fx.plan_id)
                .bind(w)
                .bind(srs_box)
                .bind(last)
                .execute(pool.as_ref())
                .await
                .unwrap();
        }
        exec(
            &pool,
            "INSERT INTO word_progress (word_key, learned_date, mastered_date) VALUES ('word2', '2026-11-01', '2026-11-05')",
        )
        .await;
        let mut conn = pool.acquire().await.unwrap();
        for _ in 0..2 {
            GrowthRepository::record_plan_conn(&mut conn, fx.plan_id, "2026-11-27")
                .await
                .unwrap();
        }
        drop(conn);
        let mut progress = GrowthRepository::new(pool.clone())
            .word_progress()
            .await
            .unwrap();
        progress.sort();
        assert_eq!(
            progress,
            vec![
                (
                    "word1".into(),
                    "2026-11-10".into(),
                    Some("2026-11-10".into())
                ),
                // 已有的更早的记录、学会过的都留着
                (
                    "word2".into(),
                    "2026-11-01".into(),
                    Some("2026-11-05".into())
                ),
            ]
        );
    }

    /// 开放题还没评出分数的作答不算高分
    #[tokio::test]
    async fn ungraded_open_answers_do_not_count_as_high_score() {
        let pool = crate::test_support::memory_pool().await;
        seed_learning(&pool).await;
        exec(
            &pool,
            "UPDATE passage_attempts SET objective_correct = 10, open_total = 4, open_score = NULL WHERE id = 801",
        )
        .await;
        assert_eq!(totals(&pool).await.6, 1, "只剩词汇题那一套");
        // 删掉以后归档里的也一样
        exec(&pool, "DELETE FROM passage_attempts WHERE id = 801").await;
        assert_eq!(totals(&pool).await.6, 1, "只剩词汇题那一套");
    }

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

    /// 对话练习的时长按每段交来的那天记（跨过午夜、第二天补小结的分开算），删掉练习后归档里还是按天、不重复（089）
    #[tokio::test]
    async fn dialogue_time_counts_on_the_day_it_was_spent() {
        let pool = crate::test_support::memory_pool().await;
        let repo = crate::repositories::dialogue_repository::DialogueRepository::new(pool.clone());
        repo.insert(&crate::repositories::dialogue_repository::NewDialogue {
            id: "d1",
            kind: "word_book",
            ref_id: 1,
            title: "t",
            mode: "auto",
            targets: &[],
        })
        .await
        .unwrap();
        // 开始那天 3 分钟，两天后补小结时 1 分钟（隔 48 小时，任何时区都是不同的两天）
        assert!(repo
            .add_time("d1", 180_000, "2026-11-20T02:00:00.000Z")
            .await
            .unwrap());
        assert!(repo
            .add_time("d1", 60_000, "2026-11-22T02:00:00.000Z")
            .await
            .unwrap());
        assert!(!repo
            .add_time("nope", 1000, "2026-11-22T02:00:00.000Z")
            .await
            .unwrap());
        let growth = GrowthRepository::new(pool.clone());
        let days = |t: Vec<(String, i64)>| t.into_iter().map(|(_, ms)| ms).collect::<Vec<_>>();
        assert_eq!(
            days(growth.daily_time().await.unwrap()),
            vec![180_000, 60_000]
        );
        let total: i64 =
            sqlx::query_scalar("SELECT active_ms FROM dialogue_sessions WHERE id = 'd1'")
                .fetch_one(pool.as_ref())
                .await
                .unwrap();
        assert_eq!(total, 240_000, "总数照样加");
        exec(&pool, "DELETE FROM dialogue_sessions WHERE id = 'd1'").await;
        assert_eq!(
            days(growth.daily_time().await.unwrap()),
            vec![180_000, 60_000],
            "删掉以后按天归档，不重复"
        );
    }
}
