-- 对话练习（D92，.claude/work/dialogue-practice/plan.md）：学生用素材里的词跟 AI 老师对话，一次练习一行。
-- 对话内容本身在 pi 会话文件里（<数据目录>/agent/dialogue/sessions），这里记练习：练哪个素材、这次的目标词、
-- 学生用上目标词的记录（代码按词形 / 词组匹配写入）、AI 留下的纠正卡片与值得记下的词、收尾总结、有效时长。
-- 素材不设外键：删素材不删练习记录（界面按 title 显示，素材已删除时说明）。

CREATE TABLE dialogue_sessions (
    -- pi 会话 id（uuid）
    id TEXT PRIMARY KEY,
    -- passage 短文或场景片段 / word_book 词汇本
    kind TEXT NOT NULL CHECK (kind IN ('passage', 'word_book')),
    ref_id INTEGER NOT NULL,
    -- 开始时素材的名字
    title TEXT NOT NULL,
    -- auto 让老师决定 / roleplay 情景对话 / chat 聊聊内容
    mode TEXT NOT NULL DEFAULT 'auto' CHECK (mode IN ('auto', 'roleplay', 'chat')),
    -- JSON：这次的目标词 [{word, meaning, forms, status}]
    targets TEXT NOT NULL DEFAULT '[]',
    -- JSON：学生用到目标词的记录 [{word, form, sentence, at, verdict?, note?}]
    uses TEXT NOT NULL DEFAULT '[]',
    -- 学生说了几句
    sentences INTEGER NOT NULL DEFAULT 0,
    -- JSON：学生说的每一句 [{index, text, at}]（纠正卡片核对「原话出自学生」用）
    lines TEXT NOT NULL DEFAULT '[]',
    -- JSON：AI 留下的纠正卡片
    cards TEXT NOT NULL DEFAULT '[]',
    -- JSON：AI 标出的值得记下的词
    new_words TEXT NOT NULL DEFAULT '[]',
    -- JSON：AI 的收尾总结；NULL = 还没收尾
    summary TEXT,
    -- 有效时长（毫秒，不含离开页面）
    active_ms INTEGER NOT NULL DEFAULT 0,
    -- active 进行中 / completed 已收尾
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'completed')),
    started_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    completed_at TEXT
);

CREATE INDEX idx_dialogue_sessions_ref ON dialogue_sessions(kind, ref_id, started_at);
CREATE INDEX idx_dialogue_sessions_completed ON dialogue_sessions(completed_at);
