-- 计划里缺题的练习先排上、创建后自动出题（D71）：任务可以「等待出题」（set_id 为空、awaiting_set = 1），
-- 后台出好这篇这种方式的题后自动挂上（set_id 填上、awaiting_set 清零）。
ALTER TABLE study_plan_passages ADD COLUMN awaiting_set INTEGER NOT NULL DEFAULT 0;
-- 同一篇可以同时等阅读题和词汇理解题（set_id 都为空）：唯一键加上练习方式
DROP INDEX idx_study_plan_passages_task;
CREATE UNIQUE INDEX idx_study_plan_passages_task ON study_plan_passages(plan_id, passage_id, COALESCE(set_id, 0), mode);
