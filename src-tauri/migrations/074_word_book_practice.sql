-- 词汇本也能出题（D69）：每个词汇本按需配一篇「练习载体」短文（origin 'word_book'，没有句子和目标词），
-- 词汇理解题组、作答、计划任务都挂在它上面，沿用现有的题组 / 作答 / 计划任务表（这些表被多处引用，不重建）。
-- 载体不进短文库、统计、词索引与标签；出题时用词汇本的词与例句做材料。
ALTER TABLE passages ADD COLUMN word_book_id INTEGER REFERENCES word_books(id) ON DELETE CASCADE;
CREATE UNIQUE INDEX idx_passages_word_book ON passages(word_book_id) WHERE word_book_id IS NOT NULL;
