//! 词汇本的练习（D69）：词汇本和短文、场景片段一样能出「词汇理解」题、自由练习、排进计划。
//! 每个词汇本按需配一篇练习载体（passages.word_book_id 不为空即是；没有句子与目标词），
//! 题组、作答、计划任务都挂在它上面；出题时用词汇本的词（释义）与例句做材料。

use crate::error::{AppError, AppResult};
use crate::logger::Logger;
use crate::repositories::passage_repository::PassageRepository;
use crate::repositories::word_repository::{examples_by_word_ids, WordRepository};
use crate::types::passage::{PassageSentence, PassageTargetWord, QuestionSetSummary};
use crate::types::Id;
use serde::Serialize;
use sqlx::SqlitePool;
use std::sync::Arc;

/// 一次出题最多带多少个词（词汇本可能有几百个词；每次换一批，多出几套就都练到）
pub const MAX_WORDS_PER_SET: usize = 40;
/// 每个词最多带几句例句
const EXAMPLES_PER_WORD: usize = 2;

/// 词汇本的题组（还没出过题时载体为空、题组为空）
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WordBookPractice {
    /// 练习载体（题组、作答挂在它上面；练习页按它打开）
    pub passage_id: Option<Id>,
    pub sets: Vec<QuestionSetSummary>,
}

/// 从词里挑这一套要练的：先排还没被出过题的词（`used` 里的次数少的在前），同样少的按 `seed` 轮换，最多 `limit` 个
pub fn pick_words<T: Clone>(
    words: &[(String, T)],
    used: &std::collections::HashMap<String, usize>,
    seed: u64,
    limit: usize,
) -> Vec<(String, T)> {
    let mut order: Vec<(usize, u64, usize)> = words
        .iter()
        .enumerate()
        .map(|(i, (w, _))| {
            let key = w.to_lowercase();
            // 简单的可复现扰动：同样少用的词每次换一批
            let mut h = seed ^ 0x9e37_79b9_7f4a_7c15;
            for b in key.bytes() {
                h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
            }
            (used.get(&key).copied().unwrap_or(0), h, i)
        })
        .collect();
    order.sort();
    let mut picked: Vec<usize> = order.into_iter().take(limit).map(|(_, _, i)| i).collect();
    // 保持词汇本里的顺序，出题时更自然
    picked.sort();
    picked.into_iter().map(|i| words[i].clone()).collect()
}

pub struct WordBookPracticeService {
    pool: Arc<SqlitePool>,
    logger: Arc<Logger>,
}

impl WordBookPracticeService {
    pub fn new(pool: Arc<SqlitePool>, logger: Arc<Logger>) -> Self {
        Self { pool, logger }
    }

    fn books(&self) -> crate::repositories::wordbook_repository::WordBookRepository {
        crate::repositories::wordbook_repository::WordBookRepository::new(
            self.pool.clone(),
            self.logger.clone(),
        )
    }

    async fn book_title(&self, book_id: Id) -> AppResult<String> {
        self.books()
            .active_title(book_id)
            .await?
            .ok_or_else(|| AppError::NotFound("词汇本不存在，可能已被删除".to_string()))
    }

    /// 词汇本的题组
    pub async fn practice(&self, book_id: Id) -> AppResult<WordBookPractice> {
        let repository = PassageRepository::new(self.pool.clone());
        let passage_id = repository.word_book_carrier(book_id).await?;
        let sets = match passage_id {
            Some(id) => repository.set_summaries(id).await?,
            None => Vec::new(),
        };
        Ok(WordBookPractice { passage_id, sets })
    }

    /// 出题前确保有练习载体（标题跟词汇本同步），返回它的编号；词汇本里没有词时拒绝
    pub async fn ensure_carrier(&self, book_id: Id) -> AppResult<Id> {
        let title = self.book_title(book_id).await?;
        let count = self.books().count_words(book_id).await?;
        if count == 0 {
            return Err(AppError::ValidationError(
                "这个词汇本还没有词，先加上要练的词".to_string(),
            ));
        }
        let mut tx = self.pool.begin().await?;
        let id = PassageRepository::ensure_word_book_carrier_conn(&mut tx, book_id, &title).await?;
        tx.commit().await?;
        Ok(id)
    }

    /// 出题材料：这一套要练的词（带释义与词汇本编号）与它们的例句。
    /// 已出过题的词往后排（按载体已有题目里的词计数），一次最多 `MAX_WORDS_PER_SET` 个
    pub async fn materials(
        &self,
        book_id: Id,
        carrier_id: Id,
    ) -> AppResult<(Vec<PassageTargetWord>, Vec<PassageSentence>)> {
        let words = WordRepository::new(self.pool.clone(), self.logger.clone())
            .find_words_by_wordbook_ids(&[book_id])
            .await?;
        if words.is_empty() {
            return Err(AppError::ValidationError(
                "这个词汇本还没有词，先加上要练的词".to_string(),
            ));
        }
        let used_rows = PassageRepository::new(self.pool.clone())
            .question_words(carrier_id)
            .await?;
        let mut used = std::collections::HashMap::new();
        for w in used_rows {
            *used.entry(w).or_insert(0usize) += 1;
        }
        let seed = crate::time::now_utc()
            .bytes()
            .fold(0u64, |h, b| h.wrapping_mul(31).wrapping_add(b as u64));
        let candidates: Vec<(String, (Id, Option<String>))> = words
            .into_iter()
            .map(|(id, word, _, meaning)| (word, (id, meaning)))
            .collect();
        let picked = pick_words(&candidates, &used, seed, MAX_WORDS_PER_SET);
        let ids: Vec<Id> = picked.iter().map(|(_, (id, _))| *id).collect();
        let examples = examples_by_word_ids(&self.pool, &ids).await?;
        let mut sentences = Vec::new();
        for id in &ids {
            for e in examples
                .get(id)
                .into_iter()
                .flatten()
                .take(EXAMPLES_PER_WORD)
            {
                if e.sentence.trim().is_empty() {
                    continue;
                }
                sentences.push(PassageSentence {
                    en: e.sentence.trim().to_string(),
                    zh: e.translation.trim().to_string(),
                    paragraph: false,
                    start_ms: None,
                    end_ms: None,
                });
            }
        }
        let targets = picked
            .into_iter()
            .map(|(word, (id, meaning))| PassageTargetWord {
                word_id: Some(id),
                word,
                required: true,
                meaning: meaning.filter(|m| !m.trim().is_empty()),
                forms: Vec::new(),
            })
            .collect();
        Ok((targets, sentences))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    use crate::services::passage::tests::seed_passage;
    use crate::test_support::{memory_pool, test_logger};

    /// 词汇本的练习载体：按需建、标题随词汇本、不进短文库；出题材料是词汇本的词与例句；没有词的词汇本不能出题
    #[tokio::test]
    async fn word_book_carrier_holds_vocab_sets_outside_the_library() {
        let pool = memory_pool().await;
        let (passage, _) = seed_passage(&pool).await; // 词汇本 970（4 个词）、971（2 个词）
        sqlx::query(
            "INSERT INTO word_examples (word_id, sentence, translation, sort_order) VALUES (9701, 'Show your passport.', '出示护照。', 0)",
        )
        .execute(pool.as_ref())
        .await
        .unwrap();
        let service = WordBookPracticeService::new(pool.clone(), test_logger());
        let empty = service.practice(970).await.unwrap();
        assert_eq!((empty.passage_id, empty.sets.len()), (None, 0));
        let carrier = service.ensure_carrier(970).await.unwrap();
        assert_eq!(service.ensure_carrier(970).await.unwrap(), carrier);
        assert_ne!(carrier, passage);
        assert_eq!(
            service.practice(970).await.unwrap().passage_id,
            Some(carrier)
        );
        let found = PassageRepository::new(pool.clone())
            .find(carrier)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            (found.title.as_str(), found.word_book_id),
            ("出国旅行", Some(970))
        );
        let library = PassageRepository::new(pool.clone())
            .list(None, None, None)
            .await
            .unwrap();
        assert!(library.iter().all(|p| p.id != carrier));

        let (targets, sentences) = service.materials(970, carrier).await.unwrap();
        assert_eq!(
            targets.iter().map(|t| t.word.as_str()).collect::<Vec<_>>(),
            ["passport", "customs", "gate", "ticket"]
        );
        assert_eq!(targets[0].meaning.as_deref(), Some("护照"));
        assert_eq!(sentences.len(), 1);
        assert_eq!(sentences[0].en, "Show your passport.");

        sqlx::query("INSERT INTO word_books (id, title, description) VALUES (972, '空本', '')")
            .execute(pool.as_ref())
            .await
            .unwrap();
        assert!(service.ensure_carrier(972).await.is_err());
        assert!(service.ensure_carrier(99999).await.is_err());
    }

    #[test]
    fn picks_least_used_words_first_and_keeps_book_order() {
        let words: Vec<(String, ())> = ["apple", "bread", "cheese", "dates"]
            .iter()
            .map(|w| (w.to_string(), ()))
            .collect();
        let used: HashMap<String, usize> = [("apple".to_string(), 2), ("cheese".to_string(), 1)]
            .into_iter()
            .collect();
        let picked: Vec<String> = pick_words(&words, &used, 7, 2)
            .into_iter()
            .map(|(w, _)| w)
            .collect();
        assert_eq!(picked, ["bread", "dates"]);
        let picked: Vec<String> = pick_words(&words, &used, 7, 3)
            .into_iter()
            .map(|(w, _)| w)
            .collect();
        assert_eq!(picked, ["bread", "cheese", "dates"]);
        assert_eq!(pick_words(&words, &used, 7, 10).len(), 4);
    }
}
