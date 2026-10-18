-- 一篇短文在计划里可以排几项练习（比如先做阅读理解、隔几天再做词汇练习，D68）：
-- 去掉 UNIQUE (plan_id, passage_id)，改为同一个计划里同一篇短文的同一套题只排一次（只朗读的任务 set_id 为空，按 0 计）。
-- SQLite 去掉表级 UNIQUE 只能重建表。study_plan_passages 是子表，没有别的表或触发器引用它，删除旧表不会级联删除任何数据；
-- 列、默认值、外键、CHECK 与索引逐项照 072 带过来。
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
    created_at TEXT NOT NULL
);

INSERT INTO study_plan_passages_new (id, plan_id, passage_id, set_id, mode, sort_order, scheduled_date, completed_at, attempt_id, created_at)
SELECT id, plan_id, passage_id, set_id, mode, sort_order, scheduled_date, completed_at, attempt_id, created_at
FROM study_plan_passages;

DROP TABLE study_plan_passages;
ALTER TABLE study_plan_passages_new RENAME TO study_plan_passages;

CREATE UNIQUE INDEX idx_study_plan_passages_task ON study_plan_passages(plan_id, passage_id, COALESCE(set_id, 0));
CREATE INDEX idx_study_plan_passages_plan ON study_plan_passages(plan_id, sort_order);
CREATE INDEX idx_study_plan_passages_date ON study_plan_passages(scheduled_date);
CREATE INDEX idx_study_plan_passages_passage ON study_plan_passages(passage_id);
CREATE INDEX idx_study_plan_passages_set ON study_plan_passages(set_id);
