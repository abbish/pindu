-- 标签支持试卷：material_tags.kind 的 CHECK 加上 'exam'（060 建表时只有 word_book / passage / video）。
-- material_tags 是叶子表（只引用 tags，没有别的表引用它），在本迁移的事务里重建不会级联删除任何数据。
-- 三个删除触发器的定义体引用 material_tags：先删掉，重建表后按原样建回，否则改表名时 SQLite 会因触发器指向不存在的表报错。

DROP TRIGGER material_tags_word_book_deleted;
DROP TRIGGER material_tags_passage_deleted;
DROP TRIGGER material_tags_video_deleted;

CREATE TABLE material_tags_new (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    kind TEXT NOT NULL CHECK (kind IN ('word_book', 'passage', 'video', 'exam')),
    ref_id INTEGER NOT NULL,
    tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    created_at TEXT NOT NULL,
    UNIQUE (kind, ref_id, tag_id)
);

INSERT INTO material_tags_new (id, kind, ref_id, tag_id, created_at)
SELECT id, kind, ref_id, tag_id, created_at FROM material_tags;

DROP TABLE material_tags;
ALTER TABLE material_tags_new RENAME TO material_tags;

CREATE INDEX idx_material_tags_tag ON material_tags(tag_id, kind);
CREATE INDEX idx_material_tags_ref ON material_tags(kind, ref_id);

CREATE TRIGGER material_tags_word_book_deleted AFTER DELETE ON word_books
BEGIN
    DELETE FROM material_tags WHERE kind = 'word_book' AND ref_id = OLD.id;
END;

CREATE TRIGGER material_tags_passage_deleted AFTER DELETE ON passages
BEGIN
    DELETE FROM material_tags WHERE kind = 'passage' AND ref_id = OLD.id;
END;

CREATE TRIGGER material_tags_video_deleted AFTER DELETE ON videos
BEGIN
    DELETE FROM material_tags WHERE kind = 'video' AND ref_id = OLD.id;
END;

CREATE TRIGGER material_tags_exam_deleted AFTER DELETE ON exams
BEGIN
    DELETE FROM material_tags WHERE kind = 'exam' AND ref_id = OLD.id;
END;
