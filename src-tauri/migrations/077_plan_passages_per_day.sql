-- 新建计划只选「练习方法 + 几天学完」（D72）：做题与朗读均匀分到这些天里，项数比天数多时一天排几项。
-- 记下每天排几项（原来固定一项，靠 passage_interval_days 隔几天一项）。
ALTER TABLE study_plans ADD COLUMN passage_per_day INTEGER NOT NULL DEFAULT 1 CHECK (passage_per_day BETWEEN 1 AND 20);
