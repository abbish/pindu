-- 试卷（模拟考试）。编号 081（079 / 080 留给同期在做的单词进度与徽章）：试卷 → 部分 → 题组 → 小题，以及作答与逐题作答（.claude/work/exam-library/plan.md §4）。
-- 程序只固定作答原型（prototype）；题型名称、参数、评分标准、分数换算都是模型按出卷方向给出的，存成 JSON。
-- 作答逐题存库（不是交卷时才写），所以能中途退出后接着考。

CREATE TABLE exams (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    title TEXT NOT NULL,
    description TEXT,
    -- 出卷方向：参照的考试、技能、难度、主题、要求、样卷（JSON，types/exam.rs::ExamDirection）
    direction TEXT NOT NULL DEFAULT '{}',
    -- 模型对这场考试的理解（Markdown，AI 规划时写入）
    understanding TEXT,
    -- draft：大纲还没出完题；ready：全部题组都有题，可以考
    status TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'ready')),
    -- 参考分的算法（JSON，ExamScale）；为空只显示原始分
    scale TEXT,
    model_name TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE exam_sections (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    exam_id INTEGER NOT NULL REFERENCES exams(id) ON DELETE CASCADE,
    sort_order INTEGER NOT NULL,
    skill TEXT NOT NULL CHECK (skill IN ('reading', 'listening', 'writing', 'speaking', 'language')),
    title TEXT NOT NULL,
    instructions TEXT,
    time_limit_sec INTEGER,
    -- 这一部分原始分的换算（JSON，SectionConversion）
    conversion TEXT
);

CREATE INDEX idx_exam_sections_exam ON exam_sections(exam_id, sort_order);

CREATE TABLE exam_groups (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    section_id INTEGER NOT NULL REFERENCES exam_sections(id) ON DELETE CASCADE,
    sort_order INTEGER NOT NULL,
    -- 题型名称（考试里的叫法）
    type_name TEXT NOT NULL,
    prototype TEXT NOT NULL CHECK (prototype IN ('select', 'match', 'fill', 'order', 'write', 'speak')),
    instructions TEXT NOT NULL DEFAULT '',
    -- 原型参数（JSON，GroupParams：共用选项、选项池、版式、评分标准……）
    params TEXT NOT NULL,
    count INTEGER NOT NULL,
    points REAL NOT NULL,
    -- 材料（JSON，GroupMaterial）；passage_id 是其中引用的短文，删除短文前据此检查
    material TEXT NOT NULL DEFAULT '{"source":"none"}',
    passage_id INTEGER REFERENCES passages(id) ON DELETE SET NULL,
    -- 给出题的要求
    brief TEXT,
    -- 听力材料最多播放几遍
    plays INTEGER,
    -- 复制自哪个已有题组（只作说明，不建外键：删题组不影响试卷）
    source_set_id INTEGER,
    -- pending：还没出题；ready：题出好了；failed：出题失败（error 是原因）
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'ready', 'failed')),
    error TEXT
);

CREATE INDEX idx_exam_groups_section ON exam_groups(section_id, sort_order);
CREATE INDEX idx_exam_groups_passage ON exam_groups(passage_id);

CREATE TABLE exam_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    group_id INTEGER NOT NULL REFERENCES exam_groups(id) ON DELETE CASCADE,
    sort_order INTEGER NOT NULL,
    -- 内容与标准答案（JSON，ItemContent / ItemAnswer）
    content TEXT NOT NULL,
    answer TEXT NOT NULL,
    explanation TEXT
);

CREATE INDEX idx_exam_items_group ON exam_items(group_id, sort_order);

CREATE TABLE exam_attempts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    exam_id INTEGER NOT NULL REFERENCES exams(id) ON DELETE CASCADE,
    -- 计划里考的（B8）；计划删掉后成为自由作答
    plan_id INTEGER REFERENCES study_plans(id) ON DELETE SET NULL,
    -- in_progress 作答中 / submitted 已交卷、主观题评分中 / graded 成绩已出
    status TEXT NOT NULL DEFAULT 'in_progress' CHECK (status IN ('in_progress', 'submitted', 'graded')),
    -- 各部分已用时间（JSON：部分 id → 毫秒）与当前所在部分
    section_elapsed TEXT NOT NULL DEFAULT '{}',
    current_section INTEGER,
    score REAL,
    total REAL,
    -- 参考分（JSON，ReportedScore）
    reported TEXT,
    grading_error TEXT,
    started_at TEXT NOT NULL,
    submitted_at TEXT,
    graded_at TEXT
);

CREATE INDEX idx_exam_attempts_exam ON exam_attempts(exam_id, started_at);

CREATE TABLE exam_responses (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    attempt_id INTEGER NOT NULL REFERENCES exam_attempts(id) ON DELETE CASCADE,
    item_id INTEGER NOT NULL REFERENCES exam_items(id) ON DELETE CASCADE,
    -- 作答（JSON，ItemResponse）
    response TEXT NOT NULL,
    score REAL,
    max_score REAL,
    -- 评语（JSON：各维度分、评语、建议）
    feedback TEXT,
    updated_at TEXT NOT NULL,
    UNIQUE (attempt_id, item_id)
);
