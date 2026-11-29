//! 对话练习的素材上下文（D95）：任何素材都能做对话练习——词汇本、短文、场景片段、原始视频（有字幕）、试卷、学习计划。
//!
//! 素材的全部内容都给 AI 老师：整理成几部分资料（原文、字幕、题目、词汇……）和一份词汇表。开场消息在篇幅上限内放全部，
//! 放不下的部分只列出名字与长短，老师需要时用练习工具 `read_material` / `search_material` 读（`mcp::dialogue_tools`）。
//! 词汇表里的每个词都算练习范围（用词记录、练习状态都覆盖全部）；按学习情况挑出的几个只是「优先练」的建议。

use crate::error::{AppError, AppResult};
use crate::logger::Logger;
use crate::repositories::tutor_repository::WordLookupRow;
use crate::services::dialogue::{book_word, display_word, find_use, word_status, words_of};
use crate::types::common::Id;
use crate::types::dialogue::DialogueTarget;
use sqlx::SqlitePool;
use std::sync::Arc;

/// 开场消息里资料（含词汇表）最多放多少字：放不下的部分让老师用工具读
pub const CONTEXT_CHARS: usize = 16_000;
/// 词汇表每一部分多少个词
const VOCAB_CHUNK: usize = 150;
/// 一部分资料最多多少字（太长的拆开）
const SECTION_CHARS: usize = 6_000;
/// 查资料最多返回几行
const SEARCH_LINES: usize = 30;

/// 素材的一部分资料
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub title: String,
    pub text: String,
}

/// 整理好的素材
pub struct Material {
    /// passage / word_book / video / exam / plan
    pub kind: String,
    pub ref_id: Id,
    /// 短文 / 场景片段 / 词汇本 / 视频 / 试卷 / 学习计划
    pub kind_label: &'static str,
    pub title: String,
    /// 一两句介绍（场景、描述、出卷方向）
    pub scene: String,
    /// 资料（不含词汇表）
    pub sections: Vec<Section>,
    /// 全部词汇（练习范围）
    pub candidates: Vec<DialogueTarget>,
}

fn chars(s: &str) -> usize {
    s.chars().count()
}

/// 太长的一段按行拆成几部分（标题后面加「（一）（二）」）
fn split_section(title: &str, text: &str) -> Vec<Section> {
    if chars(text) <= SECTION_CHARS {
        return vec![Section {
            title: title.to_string(),
            text: text.to_string(),
        }];
    }
    let mut parts: Vec<String> = vec![String::new()];
    for line in text.lines() {
        let last = parts.last_mut().unwrap();
        if !last.is_empty() && chars(last) + chars(line) > SECTION_CHARS {
            parts.push(String::new());
        }
        let last = parts.last_mut().unwrap();
        if !last.is_empty() {
            last.push('\n');
        }
        last.push_str(line);
    }
    let n = parts.len();
    parts
        .into_iter()
        .enumerate()
        .map(|(i, text)| Section {
            title: format!("{title}（{}/{n}）", i + 1),
            text,
        })
        .collect()
}

fn status_label(status: &str) -> &'static str {
    match status {
        "trouble" => "拼写常错",
        "weak" => "还没记牢",
        "mastered" => "已经掌握",
        _ => "没练过",
    }
}

/// 词汇表的一行：词（释义）｜学习情况（｜素材里的写法）
pub fn vocab_line(t: &DialogueTarget) -> String {
    let mut line = t.word.clone();
    if !t.meaning.trim().is_empty() {
        line.push_str(&format!("（{}）", t.meaning.trim()));
    }
    line.push_str(&format!("｜{}", status_label(&t.status)));
    if !t.forms.is_empty() {
        line.push_str(&format!("｜写法：{}", t.forms.join(" / ")));
    }
    line
}

/// 词汇表拆成几部分（每部分 `VOCAB_CHUNK` 个词）
pub fn vocab_sections(targets: &[DialogueTarget]) -> Vec<Section> {
    let n = targets.len();
    targets
        .chunks(VOCAB_CHUNK)
        .enumerate()
        .map(|(i, chunk)| {
            let from = i * VOCAB_CHUNK + 1;
            let to = from + chunk.len() - 1;
            Section {
                title: if n <= VOCAB_CHUNK {
                    format!("词汇表（{n} 个）")
                } else {
                    format!("词汇表 第 {from}–{to} 个（共 {n} 个）")
                },
                text: chunk.iter().map(vocab_line).collect::<Vec<_>>().join("\n"),
            }
        })
        .collect()
}

/// 全部资料（编号从 1 开始，工具按编号读）：素材本身的资料在前，词汇表在后；词汇本的词汇表就是内容，放在最前
pub fn all_sections(material: &Material) -> Vec<Section> {
    let vocab = vocab_sections(&material.candidates);
    if material.kind == "word_book" {
        vocab.into_iter().chain(material.sections.clone()).collect()
    } else {
        material.sections.iter().cloned().chain(vocab).collect()
    }
}

/// 开场消息里的资料：按顺序放全部分，放到篇幅上限为止；放不下的列出编号、名字与长短（老师用 read_material 读）
pub fn context_text(material: &Material) -> String {
    let sections = all_sections(material);
    if sections.is_empty() {
        return "（这份素材没有更多资料）".to_string();
    }
    let mut used = 0usize;
    let mut out: Vec<String> = Vec::new();
    let mut left: Vec<String> = Vec::new();
    for (i, s) in sections.iter().enumerate() {
        let size = chars(&s.text);
        if left.is_empty() && used + size <= CONTEXT_CHARS {
            used += size;
            out.push(format!("【第 {} 部分】{}\n{}", i + 1, s.title, s.text));
        } else {
            left.push(format!("第 {} 部分 {}（约 {} 字）", i + 1, s.title, size));
        }
    }
    if !left.is_empty() {
        out.push(format!(
            "【没有放在这里的部分】需要时用 read_material 按编号读、用 search_material 查词或句子：\n{}",
            left.join("\n")
        ));
    }
    out.join("\n\n")
}

/// `read_material`：读第 `part` 部分
pub fn read_part(material: &Material, part: usize) -> Result<String, String> {
    let sections = all_sections(material);
    match part.checked_sub(1).and_then(|i| sections.get(i)) {
        Some(s) => Ok(format!(
            "第 {part} 部分 / 共 {} 部分：{}\n{}",
            sections.len(),
            s.title,
            s.text
        )),
        None => Err(format!(
            "没有第 {part} 部分：这份素材的资料共 {} 部分（从 1 开始）",
            sections.len()
        )),
    }
}

/// `search_material`：在全部资料里找含这段文字（不分大小写）的行，带上所在的部分
pub fn search(material: &Material, query: &str) -> Result<String, String> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Err("query 要写要找的词或句子".to_string());
    }
    let mut hits: Vec<String> = Vec::new();
    let mut total = 0usize;
    for (i, s) in all_sections(material).iter().enumerate() {
        for line in s.text.lines().filter(|l| l.to_lowercase().contains(&q)) {
            total += 1;
            if hits.len() < SEARCH_LINES {
                hits.push(format!("[第 {} 部分] {}", i + 1, line.trim()));
            }
        }
    }
    if hits.is_empty() {
        return Ok(format!("资料里没有「{}」", query.trim()));
    }
    if total > hits.len() {
        hits.push(format!(
            "……还有 {} 行，换个更具体的说法再找",
            total - hits.len()
        ));
    }
    Ok(hits.join("\n"))
}

/// 逐句原文：英文（中文）
fn lines_text(lines: &[(String, String)]) -> String {
    lines
        .iter()
        .filter(|(en, _)| !en.trim().is_empty())
        .map(|(en, zh)| {
            if zh.trim().is_empty() {
                en.trim().to_string()
            } else {
                format!("{}（{}）", en.trim(), zh.trim())
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// 同一个词只留第一次（不分大小写）
fn dedup(targets: Vec<DialogueTarget>) -> Vec<DialogueTarget> {
    let mut out: Vec<DialogueTarget> = Vec::new();
    for t in targets {
        if !out
            .iter()
            .any(|o| o.word.to_lowercase() == t.word.to_lowercase())
        {
            out.push(t);
        }
    }
    out
}

pub struct MaterialBuilder {
    pool: Arc<SqlitePool>,
    logger: Arc<Logger>,
}

impl MaterialBuilder {
    pub fn new(pool: Arc<SqlitePool>, logger: Arc<Logger>) -> Self {
        Self { pool, logger }
    }

    /// 学习情况：按词查各词汇本里的记录
    async fn lookups(&self, words: &[String]) -> AppResult<Vec<WordLookupRow>> {
        crate::repositories::tutor_repository::lookup_words(&self.pool, words).await
    }

    pub async fn build(&self, kind: &str, ref_id: Id) -> AppResult<Material> {
        match kind {
            "passage" => self.passage(ref_id).await,
            "word_book" => self.word_book(ref_id).await,
            "video" => self.video(ref_id).await,
            "exam" => self.exam(ref_id).await,
            "plan" => self.plan(ref_id).await,
            _ => Err(AppError::ValidationError(
                "只能用词汇本、短文、场景片段、视频、试卷或学习计划做对话练习".to_string(),
            )),
        }
    }

    /// 一篇短文（或场景片段）的词汇：释义取短文里标的，没有时取词汇本或单词卡；例句取原文里用到它的那句
    async fn passage_words(
        &self,
        passage: &crate::types::passage::Passage,
    ) -> AppResult<Vec<DialogueTarget>> {
        let texts: Vec<String> = passage
            .target_words
            .iter()
            .map(|t| t.word.clone())
            .collect();
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let rows = self.lookups(&texts).await?;
        let cards =
            crate::repositories::word_card_repository::WordCardRepository::new(self.pool.clone())
                .find_many(&texts)
                .await?;
        let sentence_words: Vec<Vec<String>> =
            passage.sentences.iter().map(|s| words_of(&s.en)).collect();
        Ok(passage
            .target_words
            .iter()
            .map(|t| {
                let key = t.word.to_lowercase();
                let mine: Vec<&WordLookupRow> = rows
                    .iter()
                    .filter(|r| match t.word_id {
                        Some(id) => r.word_id == id,
                        None => r.word.to_lowercase() == key,
                    })
                    .collect();
                let meaning = t
                    .meaning
                    .clone()
                    .filter(|m| !m.trim().is_empty())
                    .or_else(|| mine.first().map(|r| r.meaning.clone()))
                    .or_else(|| cards.get(&key).map(|c| c.meaning.clone()))
                    .unwrap_or_default();
                let mut target = DialogueTarget {
                    word: display_word(&t.word, &sentence_words),
                    meaning,
                    forms: t.forms.clone(),
                    status: word_status(&mine).to_string(),
                    example: String::new(),
                    focus: false,
                };
                if let Some(i) = sentence_words
                    .iter()
                    .position(|w| find_use(w, &target).is_some())
                {
                    target.example = passage.sentences[i].en.clone();
                }
                target
            })
            .collect())
    }

    async fn get_passage(&self, id: Id) -> AppResult<crate::types::passage::Passage> {
        crate::services::passage::PassageService::new(self.pool.clone(), self.logger.clone())
            .get(id)
            .await
    }

    /// 一篇短文的资料：逐句原文（括号里是中文）
    fn passage_section(passage: &crate::types::passage::Passage, title: &str) -> Vec<Section> {
        let lines: Vec<(String, String)> = passage
            .sentences
            .iter()
            .map(|s| (s.en.clone(), s.zh.clone()))
            .collect();
        split_section(title, &lines_text(&lines))
    }

    /// 短文 / 场景片段：原文、片段的内容讲解、词汇
    async fn passage(&self, id: Id) -> AppResult<Material> {
        let passage = self.get_passage(id).await?;
        let candidates = self.passage_words(&passage).await?;
        let is_clip = passage.origin == "video";
        let mut sections = Self::passage_section(
            &passage,
            if is_clip {
                "台词（逐句，括号里是中文）"
            } else {
                "原文（逐句，括号里是中文）"
            },
        );
        let guide = crate::services::clip_guide::ClipGuideService::new(
            self.pool.clone(),
            self.logger.clone(),
        )
        .cached(id)
        .await?
        .map(|g| g.content)
        .unwrap_or_default();
        if !guide.trim().is_empty() {
            sections.extend(split_section("内容讲解（学生看过）", guide.trim()));
        }
        Ok(Material {
            kind: "passage".to_string(),
            ref_id: id,
            kind_label: if is_clip { "场景片段" } else { "短文" },
            title: passage.title.clone(),
            scene: passage
                .scene
                .clone()
                .filter(|s| !s.trim().is_empty())
                .map(|s| format!("场景：{}", s.trim()))
                .unwrap_or_default(),
            sections,
            candidates,
        })
    }

    /// 一个词汇本的词：释义、学习情况、第一句例句
    async fn book_words(&self, id: Id) -> AppResult<Vec<DialogueTarget>> {
        let words = crate::repositories::word_repository::WordRepository::new(
            self.pool.clone(),
            self.logger.clone(),
        )
        .id_texts_by_book(id)
        .await?;
        let texts: Vec<String> = words.iter().map(|(_, w)| w.clone()).collect();
        let rows = self.lookups(&texts).await?;
        let ids: Vec<Id> = words.iter().map(|(id, _)| *id).collect();
        let examples =
            crate::repositories::word_repository::examples_by_word_ids(&self.pool, &ids).await?;
        Ok(words
            .iter()
            .map(|(word_id, word)| {
                let mine: Vec<&WordLookupRow> = rows
                    .iter()
                    .filter(|r| r.word.to_lowercase() == word.to_lowercase())
                    .collect();
                DialogueTarget {
                    word: book_word(word),
                    meaning: rows
                        .iter()
                        .find(|r| r.word_id == *word_id)
                        .map(|r| r.meaning.clone())
                        .unwrap_or_default(),
                    forms: Vec::new(),
                    status: word_status(&mine).to_string(),
                    example: examples
                        .get(word_id)
                        .and_then(|e| e.first())
                        .map(|e| e.sentence.clone())
                        .unwrap_or_default(),
                    focus: false,
                }
            })
            .collect())
    }

    /// 词汇本：场景（标题 + 描述 + 标签）、全部的词
    async fn word_book(&self, id: Id) -> AppResult<Material> {
        let book = crate::repositories::wordbook_repository::WordBookRepository::new(
            self.pool.clone(),
            self.logger.clone(),
        )
        .find_by_id(id)
        .await?
        .filter(|b| b.deleted_at.is_none())
        .ok_or_else(|| AppError::NotFound("词汇本不存在，可能已被删除".to_string()))?;
        let candidates = self.book_words(id).await?;
        if candidates.is_empty() {
            return Err(AppError::ValidationError("这个词汇本还没有词".to_string()));
        }
        let scene = crate::services::prompt_profile::PromptProfileService::book_scene(
            &self.pool,
            &self.logger,
            Some(id),
        )
        .await?;
        Ok(Material {
            kind: "word_book".to_string(),
            ref_id: id,
            kind_label: "词汇本",
            title: book.title,
            scene,
            sections: Vec::new(),
            candidates,
        })
    }

    /// 原始视频：整部字幕（括号里是中文）；词汇取从它切出的场景片段的词汇
    async fn video(&self, id: Id) -> AppResult<Material> {
        use crate::repositories::video_repository::VideoRepository;
        let video = VideoRepository::get(&self.pool, id)
            .await?
            .ok_or_else(|| AppError::NotFound("视频不存在，可能已被删除".to_string()))?;
        let cues = video.cues();
        if cues.iter().all(|c| c.en.trim().is_empty()) {
            return Err(AppError::ValidationError(
                "这个视频还没有英文字幕，先在视频库里补上字幕".to_string(),
            ));
        }
        // 字幕断行把一句拆成几条的，并回一句
        let mut lines: Vec<(String, String)> = Vec::new();
        for c in &cues {
            match lines.last_mut() {
                Some((en, zh)) if c.join == Some(true) => {
                    en.push(' ');
                    en.push_str(c.en.trim());
                    if !c.zh.trim().is_empty() {
                        zh.push_str(c.zh.trim());
                    }
                }
                _ => lines.push((c.en.trim().to_string(), c.zh.trim().to_string())),
            }
        }
        let mut sections = split_section("字幕（逐句，括号里是中文）", &lines_text(&lines));
        let mut candidates = Vec::new();
        let mut clip_titles = Vec::new();
        for clip in VideoRepository::clips(&self.pool, id).await? {
            match self.get_passage(clip.passage_id).await {
                Ok(p) => {
                    clip_titles.push(p.title.clone());
                    candidates.extend(self.passage_words(&p).await?);
                }
                Err(AppError::NotFound(_)) => {}
                Err(e) => return Err(e),
            }
        }
        if !clip_titles.is_empty() {
            sections.push(Section {
                title: "从这个视频切出的场景片段".to_string(),
                text: clip_titles.join("\n"),
            });
        }
        Ok(Material {
            kind: "video".to_string(),
            ref_id: id,
            kind_label: "视频",
            title: video.title.clone(),
            scene: String::new(),
            sections,
            candidates: dedup(candidates),
        })
    }

    /// 试卷：出卷方向、每个部分的文章与题目（带答案，老师可以聊内容、讲题）；词汇取文章里标的词
    async fn exam(&self, id: Id) -> AppResult<Material> {
        use crate::types::exam::{GroupMaterial, GroupParams, ItemAnswer, ItemContent};
        let exam = crate::services::exam::ExamService::new(self.pool.clone(), self.logger.clone())
            .get(id)
            .await?;
        let d = &exam.direction;
        let scene = [
            d.exam_style.as_deref().map(|s| format!("参照的考试：{s}")),
            d.topic.as_deref().map(|s| format!("主题：{s}")),
            d.difficulty.as_deref().map(|s| format!("难度：{s}")),
            exam.summary.description.clone(),
        ]
        .into_iter()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .collect::<Vec<_>>()
        .join("；");
        let mut sections = Vec::new();
        let mut candidates = Vec::new();
        let mut seen_passages: Vec<Id> = Vec::new();
        for section in &exam.sections {
            let mut text: Vec<String> = Vec::new();
            if let Some(i) = section
                .instructions
                .as_deref()
                .filter(|i| !i.trim().is_empty())
            {
                text.push(i.trim().to_string());
            }
            for group in &section.groups {
                let g = &group.group;
                text.push(format!("〈{}〉{}", g.type_name, g.instructions.trim()));
                if let GroupMaterial::Passage { passage_id } = g.material {
                    if !seen_passages.contains(&passage_id) {
                        seen_passages.push(passage_id);
                        match self.get_passage(passage_id).await {
                            Ok(p) => {
                                let lines: Vec<(String, String)> = p
                                    .sentences
                                    .iter()
                                    .map(|s| (s.en.clone(), s.zh.clone()))
                                    .collect();
                                text.push(format!("文章《{}》：\n{}", p.title, lines_text(&lines)));
                                candidates.extend(self.passage_words(&p).await?);
                            }
                            Err(AppError::NotFound(_)) => {}
                            Err(e) => return Err(e),
                        }
                    } else {
                        text.push("（用上面那篇文章）".to_string());
                    }
                }
                let shared: Vec<String> = match &g.params {
                    GroupParams::Select { options, .. } => options.clone(),
                    GroupParams::Match { bank, .. } => bank
                        .iter()
                        .map(|b| format!("{} {}", b.key, b.text))
                        .collect(),
                    GroupParams::Fill { layout, bank, .. } => {
                        if let Some(l) = layout.as_deref().filter(|l| !l.trim().is_empty()) {
                            text.push(l.trim().to_string());
                        }
                        bank.clone()
                    }
                    _ => Vec::new(),
                };
                if !shared.is_empty() {
                    text.push(format!("选项：{}", shared.join(" / ")));
                }
                for (n, item) in group.items.iter().enumerate() {
                    let label = item
                        .source
                        .label
                        .clone()
                        .unwrap_or_else(|| (n + 1).to_string());
                    let (question, options) = match &item.content {
                        ItemContent::Select { stem, options } => (stem.clone(), options.clone()),
                        ItemContent::Match { prompt } => (prompt.clone(), Vec::new()),
                        ItemContent::Fill { blank, text } => (
                            text.clone().unwrap_or_else(|| format!("第 {blank} 空")),
                            Vec::new(),
                        ),
                        ItemContent::Order { segments } => (segments.join(" / "), Vec::new()),
                        ItemContent::Write { prompt, .. } => (prompt.clone(), Vec::new()),
                        ItemContent::Speak { prompt, text } => (
                            match text {
                                Some(t) => format!("{prompt}（{t}）"),
                                None => prompt.clone(),
                            },
                            Vec::new(),
                        ),
                    };
                    let pool: &[String] = if options.is_empty() {
                        &shared
                    } else {
                        &options
                    };
                    let answer = match &item.answer {
                        ItemAnswer::Select { correct } => correct
                            .iter()
                            .filter_map(|i| pool.get(*i).cloned())
                            .collect::<Vec<_>>()
                            .join(" / "),
                        ItemAnswer::Match { key } => key.clone(),
                        ItemAnswer::Fill { accepted } => accepted.join(" / "),
                        ItemAnswer::Order { order } => match &item.content {
                            ItemContent::Order { segments } => order
                                .iter()
                                .filter_map(|i| segments.get(*i).cloned())
                                .collect::<Vec<_>>()
                                .join(" "),
                            _ => String::new(),
                        },
                        ItemAnswer::Write {} | ItemAnswer::Speak {} => String::new(),
                    };
                    let mut line = format!("{label}. {}", question.trim());
                    if !options.is_empty() {
                        line.push_str(&format!("（选项：{}）", options.join(" / ")));
                    }
                    if !answer.is_empty() {
                        line.push_str(&format!(" → 答案：{answer}"));
                    }
                    text.push(line);
                }
            }
            sections.extend(split_section(&section.title, &text.join("\n")));
        }
        if sections.is_empty() {
            return Err(AppError::ValidationError("这份试卷还没有题目".to_string()));
        }
        Ok(Material {
            kind: "exam".to_string(),
            ref_id: id,
            kind_label: "试卷",
            title: exam.summary.title.clone(),
            scene,
            sections,
            candidates: dedup(candidates),
        })
    }

    /// 学习计划：计划里的全部单词，加上计划里的短文 / 场景片段（原文）和模拟考试（试卷名）
    async fn plan(&self, id: Id) -> AppResult<Material> {
        let plans = crate::services::study_plan::StudyPlanService::new(
            self.pool.clone(),
            self.logger.clone(),
        );
        let plan = plans.get_study_plan(id).await?;
        let words = plans.get_plan_words(id).await?;
        let mut seen: Vec<String> = Vec::new();
        let mut texts: Vec<String> = Vec::new();
        let mut meanings: Vec<String> = Vec::new();
        for w in &words {
            let key = w.word.to_lowercase();
            if w.word.trim().is_empty() || seen.contains(&key) {
                continue;
            }
            seen.push(key);
            texts.push(w.word.clone());
            meanings.push(w.meaning.clone());
        }
        let rows = self.lookups(&texts).await?;
        let mut candidates: Vec<DialogueTarget> = texts
            .iter()
            .zip(meanings)
            .map(|(word, meaning)| {
                let mine: Vec<&WordLookupRow> = rows
                    .iter()
                    .filter(|r| r.word.to_lowercase() == word.to_lowercase())
                    .collect();
                DialogueTarget {
                    word: book_word(word),
                    meaning,
                    forms: Vec::new(),
                    status: word_status(&mine).to_string(),
                    example: String::new(),
                    focus: false,
                }
            })
            .collect();
        let mut sections = Vec::new();
        let tasks = crate::services::plan_passages::PlanPassageService::new(
            self.pool.clone(),
            self.logger.clone(),
        )
        .get_plan_passages(id)
        .await?;
        let mut seen_passages: Vec<Id> = Vec::new();
        for task in tasks {
            if seen_passages.contains(&task.passage_id) {
                continue;
            }
            seen_passages.push(task.passage_id);
            match self.get_passage(task.passage_id).await {
                Ok(p) => {
                    let label = if p.origin == "video" {
                        "场景片段"
                    } else {
                        "短文"
                    };
                    sections.extend(Self::passage_section(
                        &p,
                        &format!("{label}《{}》", p.title),
                    ));
                    candidates.extend(self.passage_words(&p).await?);
                }
                Err(AppError::NotFound(_)) => {}
                Err(e) => return Err(e),
            }
        }
        let exams = crate::services::plan_exams::PlanExamService::new(
            self.pool.clone(),
            self.logger.clone(),
        )
        .of_plan(id)
        .await?;
        if !exams.is_empty() {
            sections.push(Section {
                title: "计划里的模拟考试".to_string(),
                text: exams
                    .iter()
                    .map(|e| format!("《{}》（{}）", e.title, e.scheduled_date))
                    .collect::<Vec<_>>()
                    .join("\n"),
            });
        }
        let candidates = dedup(candidates);
        if candidates.is_empty() && sections.is_empty() {
            return Err(AppError::ValidationError(
                "这个计划里还没有单词或短文".to_string(),
            ));
        }
        Ok(Material {
            kind: "plan".to_string(),
            ref_id: id,
            kind_label: "学习计划",
            title: plan.name.clone(),
            scene: plan.description.trim().to_string(),
            sections,
            candidates,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(word: &str) -> DialogueTarget {
        DialogueTarget {
            word: word.to_string(),
            meaning: "意思".to_string(),
            forms: Vec::new(),
            status: "new".to_string(),
            example: String::new(),
            focus: false,
        }
    }

    fn material(kind: &str, sections: Vec<Section>, words: usize) -> Material {
        Material {
            kind: kind.to_string(),
            ref_id: 1,
            kind_label: "短文",
            title: "t".to_string(),
            scene: String::new(),
            sections,
            candidates: (0..words).map(|i| target(&format!("word{i}"))).collect(),
        }
    }

    #[test]
    fn small_material_is_all_in_the_opening_message() {
        let m = material(
            "passage",
            vec![Section {
                title: "原文".to_string(),
                text: "I like apples.（我喜欢苹果。）".to_string(),
            }],
            3,
        );
        let text = context_text(&m);
        assert!(text.contains("【第 1 部分】原文"), "{text}");
        assert!(text.contains("【第 2 部分】词汇表（3 个）"), "{text}");
        assert!(text.contains("word2（意思）｜没练过"), "{text}");
        assert!(!text.contains("没有放在这里"), "{text}");
    }

    #[test]
    fn big_vocabulary_is_split_and_the_rest_is_read_with_tools() {
        // 2000 个词：词汇表拆成 14 部分，开场放得下的放，其余列出编号让老师用工具读；所有词都能查到
        let m = material("word_book", Vec::new(), 2000);
        let sections = all_sections(&m);
        assert_eq!(sections.len(), 14);
        assert!(sections[0].title.contains("第 1–150 个（共 2000 个）"));
        let text = context_text(&m);
        assert!(chars(&text) < CONTEXT_CHARS + 2000, "{}", chars(&text));
        assert!(text.contains("【没有放在这里的部分】"), "{text}");
        assert!(text.contains("第 14 部分"), "{text}");
        let last = read_part(&m, 14).unwrap();
        assert!(last.contains("word1999（意思）"), "{last}");
        assert!(read_part(&m, 15).unwrap_err().contains("共 14 部分"));
        assert!(read_part(&m, 0).is_err());
        let found = search(&m, "WORD1999").unwrap();
        assert!(found.contains("[第 14 部分] word1999"), "{found}");
        assert!(
            search(&m, "word").unwrap().contains("还有"),
            "太多时只列一部分"
        );
        assert!(search(&m, "zebra").unwrap().contains("没有"));
    }

    #[test]
    fn long_sections_are_split_by_lines() {
        let text = (0..400)
            .map(|i| format!("Sentence number {i} is here.（第 {i} 句。）"))
            .collect::<Vec<_>>()
            .join("\n");
        let parts = split_section("字幕", &text);
        assert!(parts.len() > 1);
        assert!(parts.iter().all(|p| chars(&p.text) <= SECTION_CHARS));
        assert!(parts[0].title.starts_with("字幕（1/"));
        let joined = parts
            .iter()
            .map(|p| p.text.clone())
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(joined, text, "拆开后一行不少");
    }
}
