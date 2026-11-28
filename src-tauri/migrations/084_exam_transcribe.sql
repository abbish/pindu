-- 照原卷录入（.claude/work/exam-transcribe/plan.md §4，D91）：扫描件 / 照片 / PDF 的练习页原样变成电子试卷。
-- 只加列：AI 出的试卷这些列都是空（origin 为 generated），行为不变。
-- 原卷文件与每页的图片在 <数据目录>/exams/sources/<试卷 id>/，表里只记页数。

-- 试卷从哪来：generated AI 出的新卷 / transcribed 照原卷录入
ALTER TABLE exams ADD COLUMN origin TEXT NOT NULL DEFAULT 'generated' CHECK (origin IN ('generated', 'transcribed'));
-- 录入说明（给学习者看）：没录的部分、整体拿不准的地方
ALTER TABLE exams ADD COLUMN source_note TEXT;
-- 原卷有几页（sources/<id>/pages/ 下的图）
ALTER TABLE exams ADD COLUMN source_pages INTEGER;

-- 这一组在原卷的第几页（JSON 数组，从 1 开始）
ALTER TABLE exam_groups ADD COLUMN pages TEXT;
-- 这一组的插图（JSON 数组：[{page, rect: [x0, y0, x1, y1]}]，方框是页面内的相对位置 0–1）
ALTER TABLE exam_groups ADD COLUMN figures TEXT;

-- 原题号（如 "5"、"(3)"）；为空时作答页连续编号
ALTER TABLE exam_items ADD COLUMN label TEXT;
-- 这道题的插图（JSON：{page, rect}）
ALTER TABLE exam_items ADD COLUMN figure TEXT;
-- 答案从哪来：paper 原卷的答案 / ai 原卷没有答案时 AI 做的 / user 学习者改过或确认过；AI 出的新题为空
ALTER TABLE exam_items ADD COLUMN answer_from TEXT CHECK (answer_from IN ('paper', 'ai', 'user'));
-- 待核对的说明（如「选项 C 看不清：nature / natural」）；核对后清空
ALTER TABLE exam_items ADD COLUMN doubt TEXT;
