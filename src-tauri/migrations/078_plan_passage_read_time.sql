-- 只朗读的计划任务记下朗读用了多久（有效时长，毫秒）：练习时长、学习总结要算上它（回归 BUG08）
ALTER TABLE study_plan_passages ADD COLUMN read_ms INTEGER NOT NULL DEFAULT 0;
