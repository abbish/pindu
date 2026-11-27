-- 每个词的成长记录（首页「我的词汇量」，D87）：第一次学过、第一次学会（记忆等级到「掌握」，点「我已掌握」跳过的不算）的本地日期。
-- 按单词（小写、去空白）一行，跨计划、跨词汇本去重；删计划、删单词不删，学会过就一直算数。
CREATE TABLE word_progress (
    word_key TEXT PRIMARY KEY,
    learned_date TEXT NOT NULL,
    mastered_date TEXT
);

-- 已有的历史：学过 = 最早一次完成的练习里有这个词（没有练习记录、只点了「我已掌握」的按标记日期）；
-- 学会 = 现在的记忆等级已到掌握且不是跳过的，日期取最后一次练习日（之前学会、后来又忘了的找不回来）
INSERT INTO word_progress (word_key, learned_date, mastered_date)
SELECT word_key, MIN(learned), MIN(mastered)
FROM (
    SELECT LOWER(TRIM(w.word)) AS word_key,
           COALESCE(
               (SELECT MIN(DATE(r.created_at, 'localtime'))
                FROM word_practice_records r
                JOIN practice_sessions ps ON ps.id = r.session_id
                WHERE r.word_id = spw.word_id AND ps.plan_id = spw.plan_id AND ps.completed = 1),
               spw.srs_last,
               DATE(spw.known_at, 'localtime'),
               DATE('now', 'localtime')
           ) AS learned,
           CASE WHEN spw.srs_box >= 4 AND spw.known_at IS NULL
                THEN COALESCE(spw.srs_last, DATE('now', 'localtime')) END AS mastered
    FROM study_plan_words spw
    JOIN words w ON w.id = spw.word_id
    WHERE (spw.srs_box >= 1 OR spw.known_at IS NOT NULL) AND TRIM(w.word) != ''
)
GROUP BY word_key;
