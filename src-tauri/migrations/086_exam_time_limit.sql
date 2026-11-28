-- 试卷的考试时长（秒）：整张卷子一个倒计时，时间到了只能交卷；为空不限时。
-- 原来按各部分限时之和算：已有试卷各部分都有限时的，照它们的总和填上（部分的限时列保留，不再参与计时）。
ALTER TABLE exams ADD COLUMN time_limit_sec INTEGER;

UPDATE exams
SET time_limit_sec = (SELECT SUM(s.time_limit_sec) FROM exam_sections s WHERE s.exam_id = exams.id)
WHERE EXISTS (SELECT 1 FROM exam_sections s WHERE s.exam_id = exams.id)
  AND NOT EXISTS (SELECT 1 FROM exam_sections s WHERE s.exam_id = exams.id AND s.time_limit_sec IS NULL);
