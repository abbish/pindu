-- 学习计划里的模拟考试：计划 + 试卷 + 排期日期；计划内一次交卷并出了成绩就算完成（.claude/work/exam-library/plan.md B8）。
-- 计划的自动完成要求试卷任务也完成；重新学习时任务回到未完成，计划内的作答转为自由作答。

CREATE TABLE study_plan_exams (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    plan_id INTEGER NOT NULL REFERENCES study_plans(id) ON DELETE CASCADE,
    exam_id INTEGER NOT NULL REFERENCES exams(id) ON DELETE CASCADE,
    -- 安排在哪天考（本地日期 YYYY-MM-DD）；到期没考的留在今日任务里
    scheduled_date TEXT NOT NULL,
    attempt_id INTEGER REFERENCES exam_attempts(id) ON DELETE SET NULL,
    completed_at TEXT,
    created_at TEXT NOT NULL,
    UNIQUE (plan_id, exam_id)
);

CREATE INDEX idx_study_plan_exams_exam ON study_plan_exams(exam_id);
CREATE INDEX idx_study_plan_exams_date ON study_plan_exams(scheduled_date);
