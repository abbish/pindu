-- 练法与熟词（D70）
-- 1) 计划的练法：sprint 突击（几天内学完、不安排复习）/ standard 标准（因词而异：一次写对就过、早期复习认读）/
--    thorough 扎实（原来的做法：三步 + 当轮小测，复习都默写）。已有计划保持原来的做法。
ALTER TABLE study_plans ADD COLUMN practice_mode TEXT NOT NULL DEFAULT 'thorough'
    CHECK (practice_mode IN ('sprint', 'standard', 'thorough'));
-- 2) 熟词：学习者标为「我会了」的时刻（UTC）；为空 = 不是熟词。熟词记为掌握，不再出现在日程与复习里，可撤销
ALTER TABLE study_plan_words ADD COLUMN known_at TEXT;
