-- 学习成长只增不减（D93）：首页的累计学习时长、学过的天数、读过的篇数与字数、徽章进度原先按现有记录现算，
-- 重新学习（删单词练习会话、清只朗读的朗读时长、删跟读记录）、删计划、删短文 / 题组 / 视频、删模拟考试或对话练习时
-- 记录被删掉，累计数就倒退。这里在记录被删（或被清零）之前，由触发器在同一个事务里把计入成长与徽章的量留一份。
--
-- 用触发器而不是在各个删除入口里写：外键级联（删计划 → 练习会话、删短文 → 题组 → 作答）也会触发，所有删除路径都覆盖到。
-- 每条原记录归档一行（来源 + 原编号 + 原完成时刻为主键，INSERT OR IGNORE）：同一件事被几个触发器先后看到也只记一次；
-- 原记录删掉或清零后，统计只从这里读到它，所以不会和现有记录重复计算。按本地日期汇总在查询时做（DATE(at, 'localtime')，与现有记录同一口径）。
--
-- 注意：以后重建下面这些表（建新表 → 拷数据 → drop → rename）会丢掉触发器，必须在同一个迁移里重新建上
-- （`growth_repository::tests::archive_triggers_exist` 会发现）。
CREATE TABLE growth_archive (
    -- practice_session 单词拼读会话 / passage_attempt 题组作答 / plan_passage 只朗读的计划任务 /
    -- exam_attempt 模拟考试 / dialogue 对话练习 / pronunciation 跟读
    source TEXT NOT NULL,
    source_id TEXT NOT NULL,
    -- 原记录的完成时刻（UTC）；本地日期在查询时换算
    at TEXT NOT NULL,
    -- 有效学习时长（毫秒）
    active_ms INTEGER NOT NULL DEFAULT 0,
    -- 读完 / 听完的短文（计入读过的篇数）与这篇的词数（计入读过的英文）
    passage_id INTEGER,
    word_count INTEGER NOT NULL DEFAULT 0,
    -- 题组作答：题组与成绩百分比（开放题还没评出分数时为 NULL，不算高分）
    set_id INTEGER,
    score_pct REAL,
    -- 跟读：句子（小写、去空白）与分数
    reading_text TEXT,
    reading_score INTEGER,
    -- 对话练习：素材（kind:ref_id）、学生说了几句、用上了几个练习词
    dialogue_ref TEXT,
    dialogue_sentences INTEGER,
    dialogue_uses INTEGER,
    archived_at TEXT NOT NULL,
    PRIMARY KEY (source, source_id, at)
);

-- 单词拼读会话（重新学习时删、删计划时级联删）
CREATE TRIGGER growth_archive_practice_session BEFORE DELETE ON practice_sessions
WHEN OLD.completed = TRUE AND OLD.end_time IS NOT NULL
BEGIN
    INSERT OR IGNORE INTO growth_archive (source, source_id, at, active_ms, archived_at)
    VALUES ('practice_session', OLD.id, OLD.end_time, COALESCE(OLD.active_time, 0),
            strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

-- 题组作答（删题组、删短文时级联删）。计划任务用这次作答完成的，读完一篇算在任务上（任务还在、会继续算读完），这里只留时长与成绩
CREATE TRIGGER growth_archive_passage_attempt BEFORE DELETE ON passage_attempts
WHEN OLD.status = 'completed' AND OLD.completed_at IS NOT NULL
BEGIN
    INSERT OR IGNORE INTO growth_archive (source, source_id, at, active_ms, passage_id, word_count, set_id, score_pct, archived_at)
    SELECT 'passage_attempt', OLD.id, OLD.completed_at, OLD.active_time,
           CASE WHEN read_it THEN OLD.passage_id END,
           CASE WHEN read_it THEN COALESCE((SELECT word_count FROM passages WHERE id = OLD.passage_id), 0) ELSE 0 END,
           OLD.set_id,
           CASE WHEN OLD.open_total > 0 AND OLD.open_score IS NULL THEN NULL
                WHEN OLD.objective_total + CASE WHEN OLD.open_total > 0 THEN OLD.open_total ELSE 0 END > 0
                THEN (OLD.objective_correct + CASE WHEN OLD.open_total > 0 THEN OLD.open_score ELSE 0 END) * 100.0
                     / (OLD.objective_total + CASE WHEN OLD.open_total > 0 THEN OLD.open_total ELSE 0 END)
                ELSE 100.0 END,
           strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
    FROM (SELECT OLD.mode IN ('reading', 'listening')
                 AND NOT EXISTS (SELECT 1 FROM study_plan_passages
                                 WHERE attempt_id = OLD.id AND completed_at IS NOT NULL) AS read_it);
END;

-- 只朗读的计划任务被删（删计划、删短文时级联删）
CREATE TRIGGER growth_archive_plan_passage BEFORE DELETE ON study_plan_passages
WHEN OLD.completed_at IS NOT NULL AND OLD.attempt_id IS NULL
BEGIN
    INSERT OR IGNORE INTO growth_archive (source, source_id, at, active_ms, passage_id, word_count, archived_at)
    VALUES ('plan_passage', OLD.id, OLD.completed_at, OLD.read_ms, OLD.passage_id,
            COALESCE((SELECT word_count FROM passages WHERE id = OLD.passage_id), 0),
            strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

-- 只朗读的计划任务回到未完成（重新学习）：那一次读完与朗读时长留下
CREATE TRIGGER growth_archive_plan_passage_reset AFTER UPDATE OF completed_at ON study_plan_passages
WHEN OLD.completed_at IS NOT NULL AND OLD.attempt_id IS NULL AND NEW.completed_at IS NOT OLD.completed_at
BEGIN
    INSERT OR IGNORE INTO growth_archive (source, source_id, at, active_ms, passage_id, word_count, archived_at)
    VALUES ('plan_passage', OLD.id, OLD.completed_at, OLD.read_ms, OLD.passage_id,
            COALESCE((SELECT word_count FROM passages WHERE id = OLD.passage_id), 0),
            strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

-- 删短文：级联删作答与计划任务时短文已经不在，词数在这里先记下（之后级联的触发器按主键忽略）
CREATE TRIGGER growth_archive_passage BEFORE DELETE ON passages
BEGIN
    INSERT OR IGNORE INTO growth_archive (source, source_id, at, active_ms, passage_id, word_count, set_id, score_pct, archived_at)
    SELECT 'passage_attempt', a.id, a.completed_at, a.active_time,
           CASE WHEN read_it THEN a.passage_id END,
           CASE WHEN read_it THEN OLD.word_count ELSE 0 END,
           a.set_id,
           CASE WHEN a.open_total > 0 AND a.open_score IS NULL THEN NULL
                WHEN a.objective_total + CASE WHEN a.open_total > 0 THEN a.open_total ELSE 0 END > 0
                THEN (a.objective_correct + CASE WHEN a.open_total > 0 THEN a.open_score ELSE 0 END) * 100.0
                     / (a.objective_total + CASE WHEN a.open_total > 0 THEN a.open_total ELSE 0 END)
                ELSE 100.0 END,
           strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
    FROM (SELECT pa.*, pa.mode IN ('reading', 'listening')
                 AND NOT EXISTS (SELECT 1 FROM study_plan_passages s
                                 WHERE s.attempt_id = pa.id AND s.completed_at IS NOT NULL) AS read_it
          FROM passage_attempts pa
          WHERE pa.passage_id = OLD.id AND pa.status = 'completed' AND pa.completed_at IS NOT NULL) a;
    -- 计划任务：读完算在任务上（用作答完成的，时长已在作答里）
    INSERT OR IGNORE INTO growth_archive (source, source_id, at, active_ms, passage_id, word_count, archived_at)
    SELECT 'plan_passage', s.id, s.completed_at, CASE WHEN s.attempt_id IS NULL THEN s.read_ms ELSE 0 END,
           OLD.id, OLD.word_count, strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
    FROM study_plan_passages s
    WHERE s.passage_id = OLD.id AND s.completed_at IS NOT NULL;
END;

-- 跟读（重新学习时删、删计划时级联删）
CREATE TRIGGER growth_archive_pronunciation BEFORE DELETE ON pronunciation_attempts
BEGIN
    INSERT OR IGNORE INTO growth_archive (source, source_id, at, reading_text, reading_score, archived_at)
    VALUES ('pronunciation', OLD.id, OLD.created_at, LOWER(TRIM(OLD.text)), OLD.score,
            strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

-- 交了卷的模拟考试（删作答、删试卷时级联删）
CREATE TRIGGER growth_archive_exam_attempt BEFORE DELETE ON exam_attempts
WHEN OLD.status != 'in_progress' AND OLD.submitted_at IS NOT NULL
BEGIN
    INSERT OR IGNORE INTO growth_archive (source, source_id, at, active_ms, archived_at)
    VALUES ('exam_attempt', OLD.id, OLD.submitted_at,
            CASE WHEN json_valid(OLD.section_elapsed)
                 THEN COALESCE((SELECT SUM(value) FROM json_each(OLD.section_elapsed)), 0) ELSE 0 END,
            strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

-- 对话练习（删记录时）
CREATE TRIGGER growth_archive_dialogue BEFORE DELETE ON dialogue_sessions
WHEN OLD.active_ms > 0 OR OLD.sentences > 0
BEGIN
    INSERT OR IGNORE INTO growth_archive (source, source_id, at, active_ms, dialogue_ref, dialogue_sentences, dialogue_uses, archived_at)
    VALUES ('dialogue', OLD.id, OLD.started_at, OLD.active_ms, OLD.kind || ':' || OLD.ref_id, OLD.sentences,
            CASE WHEN json_valid(OLD.uses) THEN json_array_length(OLD.uses) ELSE 0 END,
            strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

-- 词汇理解题答对的词（认识的词）：交卷时就记进 word_progress（只记学过，只增不减），删了题组 / 短文也还在。
-- learned_date 的含义随之是「第一次认识」：拼写练过、点了「我已掌握」或词汇理解题答对过。
CREATE TRIGGER word_progress_vocab_completed AFTER UPDATE OF status ON passage_attempts
WHEN NEW.status = 'completed' AND OLD.status IS NOT 'completed' AND NEW.completed_at IS NOT NULL
BEGIN
    INSERT INTO word_progress (word_key, learned_date)
    SELECT LOWER(TRIM(pq.word)), DATE(NEW.completed_at, 'localtime')
    FROM (SELECT json_extract(value, '$.questionId') AS qid, json_extract(value, '$.correct') AS ok
          FROM json_each(CASE WHEN json_valid(NEW.answers) THEN NEW.answers ELSE '{}' END, '$.questionResults')
          UNION ALL
          SELECT json_extract(value, '$.questionId'), json_extract(value, '$.correct')
          FROM json_each(CASE WHEN json_valid(NEW.answers) THEN NEW.answers ELSE '{}' END, '$.clozeResults')) r
    JOIN passage_questions pq ON pq.id = r.qid
    JOIN passage_question_sets qs ON qs.id = pq.set_id
    WHERE qs.mode = 'vocab' AND r.ok = 1 AND pq.word IS NOT NULL AND TRIM(pq.word) != ''
    ON CONFLICT(word_key) DO UPDATE SET learned_date = MIN(word_progress.learned_date, excluded.learned_date);
END;

-- 直接写入已完成的作答（局域网导入）同样记下
CREATE TRIGGER word_progress_vocab_inserted AFTER INSERT ON passage_attempts
WHEN NEW.status = 'completed' AND NEW.completed_at IS NOT NULL
BEGIN
    INSERT INTO word_progress (word_key, learned_date)
    SELECT LOWER(TRIM(pq.word)), DATE(NEW.completed_at, 'localtime')
    FROM (SELECT json_extract(value, '$.questionId') AS qid, json_extract(value, '$.correct') AS ok
          FROM json_each(CASE WHEN json_valid(NEW.answers) THEN NEW.answers ELSE '{}' END, '$.questionResults')
          UNION ALL
          SELECT json_extract(value, '$.questionId'), json_extract(value, '$.correct')
          FROM json_each(CASE WHEN json_valid(NEW.answers) THEN NEW.answers ELSE '{}' END, '$.clozeResults')) r
    JOIN passage_questions pq ON pq.id = r.qid
    JOIN passage_question_sets qs ON qs.id = pq.set_id
    WHERE qs.mode = 'vocab' AND r.ok = 1 AND pq.word IS NOT NULL AND TRIM(pq.word) != ''
    ON CONFLICT(word_key) DO UPDATE SET learned_date = MIN(word_progress.learned_date, excluded.learned_date);
END;

-- 已有的历史：已经完成的词汇理解作答里答对的词补进 word_progress（之前已经删掉的找不回来）
INSERT INTO word_progress (word_key, learned_date)
SELECT LOWER(TRIM(pq.word)), MIN(r.day)
FROM (SELECT DATE(a.completed_at, 'localtime') AS day, json_extract(je.value, '$.questionId') AS qid,
             json_extract(je.value, '$.correct') AS ok
      FROM passage_attempts a
      JOIN json_each(CASE WHEN json_valid(a.answers) THEN a.answers ELSE '{}' END, '$.questionResults') je
      WHERE a.status = 'completed' AND a.completed_at IS NOT NULL
      UNION ALL
      SELECT DATE(a.completed_at, 'localtime'), json_extract(je.value, '$.questionId'), json_extract(je.value, '$.correct')
      FROM passage_attempts a
      JOIN json_each(CASE WHEN json_valid(a.answers) THEN a.answers ELSE '{}' END, '$.clozeResults') je
      WHERE a.status = 'completed' AND a.completed_at IS NOT NULL) r
JOIN passage_questions pq ON pq.id = r.qid
JOIN passage_question_sets qs ON qs.id = pq.set_id
WHERE qs.mode = 'vocab' AND r.ok = 1 AND pq.word IS NOT NULL AND TRIM(pq.word) != ''
GROUP BY LOWER(TRIM(pq.word))
ON CONFLICT(word_key) DO UPDATE SET learned_date = MIN(word_progress.learned_date, excluded.learned_date);
