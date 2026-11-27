-- 得到的徽章（首页激励，D88）：徽章的条件在代码里（services/badges.rs），这里只记得到过哪些、哪天得到、看过没有（用于「新得到」与庆祝）。
-- 得到了就一直算数（比如连续天数断了也不收回）。
CREATE TABLE badges_earned (
    badge_id TEXT PRIMARY KEY,
    earned_date TEXT NOT NULL,
    seen_at TEXT
);
