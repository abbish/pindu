-- 听力材料已经播了几遍，随作答存库（原来只存在本机浏览器存储里，换电脑或清理后会归零，等于能绕过播放次数限制）。
-- JSON 对象：听力材料（短文）编号 → 已播遍数。单独一列，不混进 section_elapsed（时长统计会把它的值加总）。
ALTER TABLE exam_attempts ADD COLUMN listen_plays TEXT NOT NULL DEFAULT '{}';
