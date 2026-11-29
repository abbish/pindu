-- 对话练习第二轮（D95，.claude/work/dialogue-practice/）：
-- 1. 所有素材都能做对话练习：kind 加上 video 原始视频（有字幕）/ exam 试卷 / plan 学习计划（计划里的全部素材）。
--    SQLite 改 CHECK 要重建表（建新表 → 拷数据 → drop → rename）；还没有别的表引用它，重建不影响数据。
--    DROP TABLE 隐含的删除不触发触发器，所以重建时不会把记录归档进 growth_archive。
-- 2. 有效时长按实际计时的那一天记：界面每次交一段时长时记一行（交的时刻 + 毫秒），学习时长按这一行的本地日期汇总；
--    跨过午夜、第二天补总结时的时长都记在各自那天（原来全部记在 started_at 那天）。dialogue_sessions.active_ms 仍是总数（显示用）。
--    已有的练习没有分段记录：按原来的口径补一行（started_at + 总时长），统计结果不变。
-- 3. 087 的成长归档：练习时长改由 dialogue_time 每一行归档（删练习时外键级联删它，触发器照样触发）；
--    练习本身的归档只留徽章要用的素材、句数、用词数，时长记 0，免得重复。重建表丢掉的触发器在这里重建。

CREATE TABLE dialogue_sessions_new (
    -- pi 会话 id（uuid）
    id TEXT PRIMARY KEY,
    -- passage 短文或场景片段 / word_book 词汇本 / video 原始视频 / exam 试卷 / plan 学习计划
    kind TEXT NOT NULL CHECK (kind IN ('passage', 'word_book', 'video', 'exam', 'plan')),
    ref_id INTEGER NOT NULL,
    -- 开始时素材的名字
    title TEXT NOT NULL,
    -- auto 让老师决定 / roleplay 情景对话 / chat 聊聊内容
    mode TEXT NOT NULL DEFAULT 'auto' CHECK (mode IN ('auto', 'roleplay', 'chat')),
    -- JSON：这份素材的词汇 [{word, meaning, forms, status, focus?}]（focus = 这次优先练的）
    targets TEXT NOT NULL DEFAULT '[]',
    -- JSON：学生用到词汇的记录 [{word, form, sentence, at, verdict?, note?}]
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
    -- 有效时长总数（毫秒，不含离开页面）；按日期的明细在 dialogue_time
    active_ms INTEGER NOT NULL DEFAULT 0,
    -- active 进行中 / completed 已收尾
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'completed')),
    started_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    completed_at TEXT
);

INSERT INTO dialogue_sessions_new (id, kind, ref_id, title, mode, targets, uses, sentences, lines, cards, new_words,
                                   summary, active_ms, status, started_at, updated_at, completed_at)
SELECT id, kind, ref_id, title, mode, targets, uses, sentences, lines, cards, new_words,
       summary, active_ms, status, started_at, updated_at, completed_at
FROM dialogue_sessions;

DROP TABLE dialogue_sessions;
ALTER TABLE dialogue_sessions_new RENAME TO dialogue_sessions;

CREATE INDEX idx_dialogue_sessions_ref ON dialogue_sessions(kind, ref_id, started_at);
CREATE INDEX idx_dialogue_sessions_completed ON dialogue_sessions(completed_at);

-- 有效时长的分段记录：界面每交一次时长记一行
CREATE TABLE dialogue_time (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    dialogue_id TEXT NOT NULL REFERENCES dialogue_sessions(id) ON DELETE CASCADE,
    -- 交这一段的时刻（UTC）；学习时长按它的本地日期算
    at TEXT NOT NULL,
    active_ms INTEGER NOT NULL CHECK (active_ms > 0)
);

CREATE INDEX idx_dialogue_time_dialogue ON dialogue_time(dialogue_id);
CREATE INDEX idx_dialogue_time_at ON dialogue_time(at);

INSERT INTO dialogue_time (dialogue_id, at, active_ms)
SELECT id, started_at, active_ms FROM dialogue_sessions WHERE active_ms > 0;

-- 对话练习（删记录时）：素材、句数、用词数给徽章；时长由下面 dialogue_time 的触发器归档
CREATE TRIGGER growth_archive_dialogue BEFORE DELETE ON dialogue_sessions
WHEN OLD.active_ms > 0 OR OLD.sentences > 0
BEGIN
    INSERT OR IGNORE INTO growth_archive (source, source_id, at, active_ms, dialogue_ref, dialogue_sentences, dialogue_uses, archived_at)
    VALUES ('dialogue', OLD.id, OLD.started_at, 0, OLD.kind || ':' || OLD.ref_id, OLD.sentences,
            CASE WHEN json_valid(OLD.uses) THEN json_array_length(OLD.uses) ELSE 0 END,
            strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

-- 对话练习的一段时长（删练习时外键级联删掉）
CREATE TRIGGER growth_archive_dialogue_time BEFORE DELETE ON dialogue_time
BEGIN
    INSERT OR IGNORE INTO growth_archive (source, source_id, at, active_ms, archived_at)
    VALUES ('dialogue_time', CAST(OLD.id AS TEXT), OLD.at, OLD.active_ms,
            strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;
