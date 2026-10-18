-- 词汇练习（D66）：题组新增 mode 'vocab'（全英文的词义理解训练），学习计划可以排这类任务。
-- 1) 题目记下练的是哪个词（word）与句子的中文（stem_zh，答完才显示）；其他题型为空。
ALTER TABLE passage_questions ADD COLUMN word TEXT;
ALTER TABLE passage_questions ADD COLUMN stem_zh TEXT;

-- 2) 计划里的短文任务：mode 的 CHECK 加上 vocab。SQLite 改约束只能重建表。
--    没有别的表或触发器引用 study_plan_passages（它只是子表），删除旧表不会级联删除任何数据，可以在普通事务里重建；
--    列、默认值、外键、UNIQUE 与索引逐项照 056 带过来。
CREATE TABLE study_plan_passages_new (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    plan_id INTEGER NOT NULL REFERENCES study_plans(id) ON DELETE CASCADE,
    passage_id INTEGER NOT NULL REFERENCES passages(id) ON DELETE CASCADE,
    -- 为空：没有题组，只朗读 / 自由学习，点「读完了」算完成
    set_id INTEGER REFERENCES passage_question_sets(id) ON DELETE SET NULL,
    mode TEXT NOT NULL DEFAULT 'reading' CHECK (mode IN ('reading', 'listening', 'vocab')),
    sort_order INTEGER NOT NULL,
    -- 本地日历日期 YYYY-MM-DD
    scheduled_date TEXT NOT NULL,
    -- 完成时刻（UTC）；完成后日期与题组锁定
    completed_at TEXT,
    -- 完成这项任务的作答（只读任务为空）
    attempt_id INTEGER REFERENCES passage_attempts(id) ON DELETE SET NULL,
    created_at TEXT NOT NULL,
    UNIQUE (plan_id, passage_id)
);

INSERT INTO study_plan_passages_new (id, plan_id, passage_id, set_id, mode, sort_order, scheduled_date, completed_at, attempt_id, created_at)
SELECT id, plan_id, passage_id, set_id, mode, sort_order, scheduled_date, completed_at, attempt_id, created_at
FROM study_plan_passages;

DROP TABLE study_plan_passages;
ALTER TABLE study_plan_passages_new RENAME TO study_plan_passages;

CREATE INDEX idx_study_plan_passages_plan ON study_plan_passages(plan_id, sort_order);
CREATE INDEX idx_study_plan_passages_date ON study_plan_passages(scheduled_date);
CREATE INDEX idx_study_plan_passages_passage ON study_plan_passages(passage_id);
CREATE INDEX idx_study_plan_passages_set ON study_plan_passages(set_id);
