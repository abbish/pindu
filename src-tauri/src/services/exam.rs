//! 试卷（模拟考试）的业务：新建、出卷方向、改大纲、复制已有题组、改题、删除（plan exam-library §5）。
//! 界面与 AI 老师（MCP 工具）调同一组方法。结构的规则（校验、映射）在 `crate::exam`。
//! AI 规划与出题（B5）、作答（B4）不在这里。

use crate::error::{AppError, AppResult};
use crate::exam::legacy::from_question_set;
use crate::exam::validate::{validate_items, validate_outline};
use crate::logger::Logger;
use crate::repositories::exam_repository::ExamRepository;
use crate::services::exam_attempt::ExamAttemptService;

/// 有一次考试还在评写作 / 口语时不能改答案、分值：评分任务按开始时的题目写分
const GRADING_IN_PROGRESS: &str = "这份试卷有一次考试还在评分，评完再改答案或分值";
use crate::services::passage::PassageService;
use crate::types::common::Id;
use crate::types::exam::{
    AddExamQuestionSetRequest, AnswerFrom, CreateExamRequest, ExamDetail, ExamDirection,
    ExamGroupDetail, ExamItem, ExamOutline, ExamSectionDetail, ExamSummary, GroupMaterial,
    ItemDraft, ItemSource, OutlineGroup, OutlineSection, Prototype, PrototypeInfo,
    SaveExamOutlineRequest, Skill, UpdateExamDirectionRequest, UpdateExamGroupRequest,
    UpdateExamInfoRequest, UpdateExamItemRequest, UpdateExamSectionRequest,
};
use serde_json::json;
use sqlx::SqlitePool;
use std::sync::Arc;

pub const TITLE_MAX: usize = 100;
const DESCRIPTION_MAX: usize = 500;
const STYLE_MAX: usize = 60;
const DIFFICULTY_MAX: usize = 100;
const TOPIC_MAX: usize = 200;
const REQUIREMENTS_MAX: usize = 1000;
const SAMPLE_MAX: usize = 8000;

fn trimmed(value: &Option<String>) -> Option<String> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

fn too_long(value: &Option<String>, max: usize, what: &str) -> AppResult<()> {
    if value.as_deref().is_some_and(|v| v.chars().count() > max) {
        return Err(AppError::ValidationError(format!("{what}最多 {max} 个字")));
    }
    Ok(())
}

/// 出卷方向：去空白、校验长度、技能去重且至少一项
pub fn clean_direction(direction: &ExamDirection) -> AppResult<ExamDirection> {
    let mut skills: Vec<Skill> = Vec::new();
    for s in &direction.skills {
        if !skills.contains(s) {
            skills.push(*s);
        }
    }
    if skills.is_empty() {
        return Err(AppError::ValidationError(
            "至少选一项要考的技能".to_string(),
        ));
    }
    let clean = ExamDirection {
        exam_style: trimmed(&direction.exam_style),
        skills,
        difficulty: trimmed(&direction.difficulty),
        topic: trimmed(&direction.topic),
        requirements: trimmed(&direction.requirements),
        sample: trimmed(&direction.sample),
        materials: {
            let mut seen = Vec::new();
            for m in &direction.materials {
                if !matches!(m.kind.as_str(), "passage" | "word_book") {
                    return Err(AppError::ValidationError(format!(
                        "素材种类不正确：{}",
                        m.kind
                    )));
                }
                if !seen.contains(m) {
                    seen.push(m.clone());
                }
            }
            seen
        },
    };
    too_long(&clean.exam_style, STYLE_MAX, "参照的考试")?;
    too_long(&clean.difficulty, DIFFICULTY_MAX, "难度")?;
    too_long(&clean.topic, TOPIC_MAX, "主题")?;
    too_long(&clean.requirements, REQUIREMENTS_MAX, "要求")?;
    too_long(&clean.sample, SAMPLE_MAX, "样卷说明")?;
    Ok(clean)
}

fn clean_title(title: &str) -> AppResult<String> {
    let title = title.trim();
    if title.is_empty() {
        return Err(AppError::ValidationError("试卷名称不能为空".to_string()));
    }
    if title.chars().count() > TITLE_MAX {
        return Err(AppError::ValidationError(format!(
            "试卷名称最多 {TITLE_MAX} 个字"
        )));
    }
    Ok(title.to_string())
}

/// 没给名称时的默认名
pub fn default_title(direction: &ExamDirection) -> String {
    match &direction.exam_style {
        Some(style) => format!("{style} 模拟卷"),
        None => "模拟试卷".to_string(),
    }
}

fn problems_error(problems: Vec<String>) -> AppError {
    AppError::ValidationError(problems.join("\n"))
}

/// 已保存的结构 → 大纲（带编号）
pub fn outline_of(
    sections: &[ExamSectionDetail],
    scale: Option<crate::types::exam::ExamScale>,
) -> ExamOutline {
    ExamOutline {
        sections: sections
            .iter()
            .map(|s| OutlineSection {
                id: Some(s.id),
                skill: s.skill,
                title: s.title.clone(),
                instructions: s.instructions.clone(),
                time_limit_sec: s.time_limit_sec,
                conversion: s.conversion.clone(),
                groups: s.groups.iter().map(|g| g.group.clone()).collect(),
            })
            .collect(),
        scale,
    }
}

fn drafts_of(group: &ExamGroupDetail) -> Vec<ItemDraft> {
    group
        .items
        .iter()
        .map(|i| ItemDraft {
            content: i.content.clone(),
            answer: i.answer.clone(),
            explanation: i.explanation.clone(),
            source: i.source.clone(),
        })
        .collect()
}

/// 改一道题时和原卷的对应：题号、插图没传就保留原来的；答案来源由程序记——
/// 录入的题改了答案记为学习者改过（`user`），没改答案保持原样；待核对说明不在这里清（核对是单独的动作）
fn merged_source(existing: &ExamItem, draft: &ItemDraft) -> ItemSource {
    let old = &existing.source;
    ItemSource {
        label: draft.source.label.clone().or_else(|| old.label.clone()),
        figure: draft.source.figure.clone().or_else(|| old.figure.clone()),
        answer_from: match old.answer_from {
            Some(_) if draft.answer != existing.answer => Some(AnswerFrom::User),
            from => from,
        },
        doubt: old.doubt.clone(),
    }
}

/// 每种原型的说明与示例（界面的大纲编辑、AI 老师拼大纲时看）
pub fn prototypes() -> Vec<PrototypeInfo> {
    Prototype::ALL
        .iter()
        .map(|&p| {
            let (description, params, item) = match p {
                Prototype::Select => (
                    "从选项里选一个或几个：单选、多选、判断（T/F/NG、Y/N/NG）。题组可以给共用选项（options），这时每题不带选项；multi 多选，partial 多选按比例给分。答案是正确选项的下标（从 0 开始）。",
                    json!({ "prototype": "select", "options": ["True", "False", "Not Given"], "multi": false }),
                    json!({ "content": { "prototype": "select", "stem": "The museum opened in 1990.", "options": [] },
                            "answer": { "prototype": "select", "correct": [2] } }),
                ),
                Prototype::Match => (
                    "一组条目各自从共用的选项池（bank）里选：标题匹配、段落信息匹配、观点和人物匹配、配对。选项可以比条目多；reuse 表示一个选项能用于多个条目。答案是选项的 key。",
                    json!({ "prototype": "match", "bank": [{ "key": "i", "text": "A rising cost" }, { "key": "ii", "text": "An unexpected ally" }, { "key": "iii", "text": "Looking ahead" }], "reuse": false }),
                    json!({ "content": { "prototype": "match", "prompt": "Paragraph B" },
                            "answer": { "prototype": "match", "key": "ii" } }),
                ),
                Prototype::Fill => (
                    "在空位里写词：完形、选词填空、句子 / 表格 / 笔记 / 摘要填空、听写。题组的 layout 是版式（Markdown），空位写 [[1]]、[[2]]…，每空一道小题；没有版式时每题自带一句含 [[n]] 的话（text）。bank 是选词池（选词填空），maxWords 是每空字数上限。答案 accepted 是可接受的写法。",
                    json!({ "prototype": "fill", "layout": "Name: [[1]]\n\nArrival date: [[2]]", "bank": [], "maxWords": 2 }),
                    json!({ "content": { "prototype": "fill", "blank": 1 },
                            "answer": { "prototype": "fill", "accepted": ["Sarah Lee"] } }),
                ),
                Prototype::Order => (
                    "把打乱的片段排出顺序：段落排序、句子排序。segments 是显示的顺序，答案 order 依次是正确顺序里各片段的下标；partial 按位置给部分分。",
                    json!({ "prototype": "order", "partial": true }),
                    json!({ "content": { "prototype": "order", "segments": ["Then add the eggs.", "First, melt the butter.", "Finally, bake for 20 minutes."] },
                            "answer": { "prototype": "order", "order": [1, 0, 2] } }),
                ),
                Prototype::Write => (
                    "写一段文字，AI 按评分标准（rubric，1–6 个维度，每维有满分与各档说明）打分：简答、翻译、写作。可以给字数要求（minWords / maxWords）和参考范文（reference）。",
                    json!({ "prototype": "write", "minWords": 120, "maxWords": 180, "rubric": { "criteria": [
                        { "name": "内容", "max": 5, "descriptors": "要点齐全、切题" },
                        { "name": "语言", "max": 5, "descriptors": "用词准确、句式多样、错误少" }
                    ] } }),
                    json!({ "content": { "prototype": "write", "prompt": "Write an email to your friend about your weekend.", "reference": null },
                            "answer": { "prototype": "write" } }),
                ),
                Prototype::Speak => (
                    "录音作答，只能放在口语部分。mode 为 read_aloud 时朗读给定的文字（text），本机评发音；为 respond 时回答问题或话题陈述，转写后 AI 按评分标准评（必须有 rubric）。prepSec 准备时间，speakSec 作答时间上限（5–600 秒）。",
                    json!({ "prototype": "speak", "mode": "respond", "prepSec": 60, "speakSec": 120, "rubric": { "criteria": [
                        { "name": "流利与连贯", "max": 9 }, { "name": "词汇", "max": 9 }
                    ] } }),
                    json!({ "content": { "prototype": "speak", "prompt": "Describe a place you would like to visit.", "text": null },
                            "answer": { "prototype": "speak" } }),
                ),
            };
            PrototypeInfo {
                prototype: p,
                label: p.label().to_string(),
                description: description.to_string(),
                objective: p.is_objective(),
                params_example: params,
                item_example: item,
            }
        })
        .collect()
}

pub struct ExamService {
    pool: Arc<SqlitePool>,
    logger: Arc<Logger>,
    repo: ExamRepository,
}

impl ExamService {
    pub fn new(pool: Arc<SqlitePool>, logger: Arc<Logger>) -> Self {
        let repo = ExamRepository::new(pool.clone());
        Self { pool, logger, repo }
    }

    pub async fn list(&self) -> AppResult<Vec<ExamSummary>> {
        self.repo.list().await
    }

    /// 重新规划前：考过的试卷不能整份重排（考过的题不能换，见 `ExamRepository::ensure_group_unanswered_conn`），
    /// 在调用模型之前就拒绝，不白等一轮
    pub async fn ensure_can_replan(&self, exam_id: Id) -> AppResult<()> {
        if self.repo.exam_answered(exam_id).await? {
            return Err(AppError::ValidationError(
                "这份试卷已经考过，重新规划会换掉考过的题，以前的成绩报告就对不上了。可以用「照这份的结构新建…」另出一份，或者先在「成绩记录」里删掉成绩".to_string(),
            ));
        }
        Ok(())
    }

    /// AI 规划、出题、读样卷只用于 AI 出的卷：照原卷录入的试卷内容来自原卷，录得不对时重录那一组（D91）
    pub fn ensure_generated(exam: &ExamDetail) -> AppResult<()> {
        if exam.summary.origin == crate::types::exam::ExamOrigin::Transcribed {
            return Err(AppError::ValidationError(
                "这份试卷是照原卷录入的，不能让 AI 规划或出题。哪一组录得不对，可以重新录那一组"
                    .to_string(),
            ));
        }
        Ok(())
    }

    /// 重出指定的题组前：考过的组不能重出
    pub async fn ensure_can_regenerate(&self, group_ids: &[Id]) -> AppResult<()> {
        let mut conn = self.pool.acquire().await?;
        for id in group_ids {
            ExamRepository::ensure_group_unanswered_conn(&mut conn, *id).await?;
        }
        Ok(())
    }

    pub async fn get(&self, id: Id) -> AppResult<ExamDetail> {
        let (exam, summary) = self
            .repo
            .find(id)
            .await?
            .ok_or_else(|| AppError::NotFound("试卷不存在，可能已被删除".to_string()))?;
        let sections = self.repo.structure(id).await?;
        Ok(ExamDetail {
            summary,
            direction: exam.direction,
            understanding: exam.understanding,
            scale: exam.scale,
            model_name: exam.model_name,
            source_note: exam.source_note,
            source_pages: exam.source_pages,
            sections,
        })
    }

    /// 新建试卷：只有出卷方向；带 `copy_from_exam_id` 时复制那份试卷的结构（不复制题目）
    pub async fn create(&self, request: &CreateExamRequest) -> AppResult<ExamDetail> {
        let direction = clean_direction(&request.direction)?;
        let title = match trimmed(&request.title) {
            Some(t) => clean_title(&t)?,
            None => default_title(&direction),
        };
        let source = match request.copy_from_exam_id {
            Some(id) => Some(self.get(id).await?),
            None => None,
        };
        let mut tx = self.repo.begin().await?;
        let id = ExamRepository::insert_exam_conn(
            &mut tx,
            &title,
            None,
            &direction,
            source.as_ref().and_then(|s| s.scale.as_ref()),
        )
        .await?;
        if let Some(source) = &source {
            for (si, section) in source.sections.iter().enumerate() {
                let outline = outline_of(std::slice::from_ref(section), None);
                let section_id =
                    ExamRepository::insert_section_conn(&mut tx, id, si, &outline.sections[0])
                        .await?;
                for (gi, group) in section.groups.iter().enumerate() {
                    let mut g = group.group.clone();
                    g.id = None;
                    ExamRepository::insert_group_conn(&mut tx, section_id, gi, &g, "pending")
                        .await?;
                }
            }
        }
        tx.commit().await?;
        self.logger.info(
            "EXAM",
            &format!(
                "新建试卷 {id}《{title}》{}",
                source
                    .as_ref()
                    .map(|s| format!("（照试卷 {} 的结构）", s.summary.id))
                    .unwrap_or_default()
            ),
        );
        self.get(id).await
    }

    pub async fn update_direction(
        &self,
        request: &UpdateExamDirectionRequest,
    ) -> AppResult<ExamDetail> {
        let direction = clean_direction(&request.direction)?;
        if !self
            .repo
            .update_direction(request.exam_id, &direction)
            .await?
        {
            return Err(AppError::NotFound("试卷不存在，可能已被删除".to_string()));
        }
        self.get(request.exam_id).await
    }

    pub async fn update_info(&self, request: &UpdateExamInfoRequest) -> AppResult<ExamDetail> {
        let title = clean_title(&request.title)?;
        let description = trimmed(&request.description);
        too_long(&description, DESCRIPTION_MAX, "说明")?;
        if !self
            .repo
            .update_info(request.exam_id, &title, description.as_deref())
            .await?
        {
            return Err(AppError::NotFound("试卷不存在，可能已被删除".to_string()));
        }
        if let Some(seconds) = request.time_limit_sec {
            if seconds > 24 * 3600 {
                return Err(AppError::ValidationError(
                    "考试时长最多 24 小时".to_string(),
                ));
            }
            self.repo
                // 0 = 学习者选了不限时（和「还没定」的 NULL 分开，重新规划不会再补上时长）
                .set_time_limit(request.exam_id, seconds.max(0))
                .await?;
        }
        self.get(request.exam_id).await
    }

    /// 材料引用的短文 / 词汇本要存在
    async fn check_materials(&self, outline: &ExamOutline) -> AppResult<()> {
        let mut passages = Vec::new();
        let mut books = Vec::new();
        for g in outline.sections.iter().flat_map(|s| &s.groups) {
            match &g.material {
                GroupMaterial::Passage { passage_id } if !passages.contains(passage_id) => {
                    passages.push(*passage_id)
                }
                GroupMaterial::WordBook { book_id } if !books.contains(book_id) => {
                    books.push(*book_id)
                }
                _ => {}
            }
        }
        let found = self.repo.existing_passages(&passages).await?;
        let missing: Vec<String> = passages
            .iter()
            .filter(|id| !found.contains(id))
            .map(|id| id.to_string())
            .collect();
        if !missing.is_empty() {
            return Err(AppError::ValidationError(format!(
                "找不到这些短文：{}（可能已被删除）",
                missing.join("、")
            )));
        }
        let found = self.repo.existing_books(&books).await?;
        let missing: Vec<String> = books
            .iter()
            .filter(|id| !found.contains(id))
            .map(|id| id.to_string())
            .collect();
        if !missing.is_empty() {
            return Err(AppError::ValidationError(format!(
                "找不到这些词汇本：{}（可能已被删除）",
                missing.join("、")
            )));
        }
        Ok(())
    }

    /// 整体替换大纲。带编号的部分 / 题组就地更新：题组的题目在新参数下仍然合格、材料没变就保留，
    /// 否则清掉等重新出题；不在新大纲里的部分 / 题组连同题目删除
    pub async fn save_outline(&self, request: &SaveExamOutlineRequest) -> AppResult<ExamDetail> {
        let outline = &request.outline;
        let problems = validate_outline(outline);
        if !problems.is_empty() {
            return Err(problems_error(problems));
        }
        self.check_materials(outline).await?;
        let current = self.get(request.exam_id).await?;
        let current_groups: Vec<&ExamGroupDetail> =
            current.sections.iter().flat_map(|s| &s.groups).collect();
        let existing_of = |group: &OutlineGroup| {
            group
                .id
                .and_then(|id| current_groups.iter().find(|g| g.group.id == Some(id)))
                .copied()
        };
        // 考过的试卷：新加的题组会让满分变了、以前的成绩对不上（和复制题组进来一样不允许）
        let adds_group = outline
            .sections
            .iter()
            .flat_map(|s| &s.groups)
            .any(|g| existing_of(g).is_none());
        if adds_group && self.repo.exam_answered(request.exam_id).await? {
            return Err(AppError::ValidationError(
                "这份试卷已经考过，加题会让以前的成绩对不上。可以用「照这份的结构新建…」另出一份再加".to_string(),
            ));
        }
        // 保留下来的题组改了分值或参数：已交卷的成绩要按新的重算（评分中改，评完的分会按旧的算）
        let rescored: Vec<(Id, f64)> = outline
            .sections
            .iter()
            .flat_map(|s| &s.groups)
            .filter_map(|g| {
                let old = existing_of(g)?;
                let changed = (old.group.points - g.points).abs() > f64::EPSILON
                    || old.group.params != g.params;
                changed.then(|| (old.group.id.unwrap_or_default(), old.group.points))
            })
            .collect();
        if !rescored.is_empty() && self.repo.exam_grading(request.exam_id).await? {
            return Err(AppError::ValidationError(GRADING_IN_PROGRESS.to_string()));
        }

        let mut tx = self.repo.begin().await?;
        let mut kept_sections = Vec::new();
        let mut kept_groups = Vec::new();
        let mut cleared = 0usize;
        for (si, section) in outline.sections.iter().enumerate() {
            let section_id = match section
                .id
                .filter(|id| current.sections.iter().any(|s| s.id == *id))
            {
                Some(id) => {
                    ExamRepository::update_section_conn(&mut tx, id, si, section).await?;
                    id
                }
                None => {
                    ExamRepository::insert_section_conn(&mut tx, request.exam_id, si, section)
                        .await?
                }
            };
            kept_sections.push(section_id);
            for (gi, group) in section.groups.iter().enumerate() {
                match existing_of(group) {
                    Some(old) => {
                        let id = old.group.id.unwrap_or_default();
                        let items = drafts_of(old);
                        let keep = !items.is_empty()
                            && old.group.material == group.material
                            && validate_items(group, &items).is_empty();
                        if !keep && !items.is_empty() {
                            ExamRepository::replace_items_conn(&mut tx, id, &[]).await?;
                            cleared += 1;
                        }
                        let status = if keep { "ready" } else { "pending" };
                        ExamRepository::update_group_conn(
                            &mut tx, id, section_id, gi, group, status,
                        )
                        .await?;
                        kept_groups.push(id);
                    }
                    None => {
                        let mut g = group.clone();
                        g.id = None;
                        let id = ExamRepository::insert_group_conn(
                            &mut tx, section_id, gi, &g, "pending",
                        )
                        .await?;
                        kept_groups.push(id);
                    }
                }
            }
        }
        ExamRepository::delete_groups_except_conn(&mut tx, request.exam_id, &kept_groups).await?;
        ExamRepository::delete_sections_except_conn(&mut tx, request.exam_id, &kept_sections)
            .await?;
        ExamRepository::update_scale_conn(&mut tx, request.exam_id, outline.scale.as_ref()).await?;
        ExamRepository::refresh_status_conn(&mut tx, request.exam_id).await?;
        tx.commit().await?;
        // 还没定考试时长：照各部分的限时定下（AI 规划或原卷上印着的），之后学习者可以改
        self.repo.fill_time_limit(request.exam_id).await?;
        if !rescored.is_empty() {
            let attempts = ExamAttemptService::new(self.pool.clone(), self.logger.clone());
            for (group_id, old_points) in &rescored {
                attempts
                    .regrade_group(request.exam_id, *group_id, *old_points, None)
                    .await?;
            }
        }
        self.logger.info(
            "EXAM",
            &format!(
                "保存试卷 {} 的大纲：{} 部分、{} 组题{}",
                request.exam_id,
                outline.sections.len(),
                kept_groups.len(),
                if cleared > 0 {
                    format!("，{cleared} 组的题目因结构变化清掉")
                } else {
                    String::new()
                }
            ),
        );
        self.get(request.exam_id).await
    }

    /// 复制一套已有题组进试卷（快照）：按题型分成几组，放进指定部分或新建的部分
    pub async fn add_question_set(
        &self,
        request: &AddExamQuestionSetRequest,
    ) -> AppResult<ExamDetail> {
        // 考过的试卷加题：满分变了，以前的成绩就对不上（重算会按新卷面算）
        if self.repo.exam_answered(request.exam_id).await? {
            return Err(AppError::ValidationError(
                "这份试卷已经考过，加题会让以前的成绩对不上。可以用「照这份的结构新建…」另出一份再加".to_string(),
            ));
        }
        let passages = PassageService::new(self.pool.clone(), self.logger.clone());
        let set = passages.get_set(request.set_id).await?;
        let passage = passages.get(set.passage_id).await?;
        let current = self.get(request.exam_id).await?;

        let sentences: Vec<String> = passage.sentences.iter().map(|s| s.en.clone()).collect();
        let answers: Vec<String> = set
            .questions
            .iter()
            .filter(|q| q.kind == "cloze")
            .filter_map(|q| q.answer.clone())
            .collect();
        let distractors: Vec<String> = set
            .cloze_bank
            .iter()
            .filter(|w| !answers.iter().any(|a| a.eq_ignore_ascii_case(w)))
            .cloned()
            .collect();
        let mapped = from_question_set(&set.questions, &sentences, &distractors);
        if mapped.is_empty() {
            return Err(AppError::ValidationError(
                "这套题里没有能放进试卷的题目".to_string(),
            ));
        }
        // 词汇本的练习载体没有正文：题目本身就是材料
        let material = if passage.word_book_id.is_some() {
            GroupMaterial::None
        } else {
            GroupMaterial::Passage {
                passage_id: passage.id,
            }
        };
        let groups: Vec<(OutlineGroup, Vec<ItemDraft>)> = mapped
            .into_iter()
            .map(|m| {
                let group = OutlineGroup {
                    id: None,
                    type_name: m.type_name,
                    instructions: m.instructions,
                    params: m.params,
                    count: m.items.len() as u32,
                    points: m.points,
                    material: material.clone(),
                    brief: None,
                    plays: None,
                    source_set_id: Some(set.id),
                };
                (group, m.items)
            })
            .collect();

        // 放进哪个部分；校验加进去之后的整份大纲
        let mut outline = outline_of(&current.sections, current.scale.clone());
        let target = match request.section_id {
            Some(id) => Some(
                outline
                    .sections
                    .iter()
                    .position(|s| s.id == Some(id))
                    .ok_or_else(|| AppError::NotFound("试卷里没有这个部分".to_string()))?,
            ),
            None => None,
        };
        let new_section = OutlineSection {
            id: None,
            skill: match set.mode.as_str() {
                "listening" => Skill::Listening,
                "vocab" => Skill::Language,
                _ => Skill::Reading,
            },
            title: passage.title.clone(),
            instructions: None,
            time_limit_sec: None,
            conversion: None,
            groups: Vec::new(),
        };
        let index = match target {
            Some(i) => i,
            None => {
                outline.sections.push(new_section.clone());
                outline.sections.len() - 1
            }
        };
        outline.sections[index]
            .groups
            .extend(groups.iter().map(|(g, _)| g.clone()));
        let mut problems = validate_outline(&outline);
        for (g, items) in &groups {
            problems.extend(validate_items(g, items));
        }
        if !problems.is_empty() {
            return Err(problems_error(problems));
        }

        let mut tx = self.repo.begin().await?;
        let section_id = match target {
            Some(i) => outline.sections[i].id.unwrap_or_default(),
            None => {
                ExamRepository::insert_section_conn(&mut tx, request.exam_id, index, &new_section)
                    .await?
            }
        };
        let start = outline.sections[index].groups.len() - groups.len();
        for (k, (group, items)) in groups.iter().enumerate() {
            let id =
                ExamRepository::insert_group_conn(&mut tx, section_id, start + k, group, "ready")
                    .await?;
            ExamRepository::replace_items_conn(&mut tx, id, items).await?;
        }
        ExamRepository::refresh_status_conn(&mut tx, request.exam_id).await?;
        tx.commit().await?;
        self.logger.info(
            "EXAM",
            &format!(
                "试卷 {} 复制了题组 {}：{} 组题",
                request.exam_id,
                set.id,
                groups.len()
            ),
        );
        self.get(request.exam_id).await
    }

    /// 改一道题：改完这组仍要合格
    pub async fn update_item(&self, request: &UpdateExamItemRequest) -> AppResult<ExamDetail> {
        let (exam_id, group_id) = self
            .repo
            .item_owner(request.item_id)
            .await?
            .ok_or_else(|| AppError::NotFound("题目不存在，可能已被删除".to_string()))?;
        let exam = self.get(exam_id).await?;
        let group = exam
            .sections
            .iter()
            .flat_map(|s| &s.groups)
            .find(|g| g.group.id == Some(group_id))
            .ok_or_else(|| AppError::NotFound("题组不存在，可能已被删除".to_string()))?;
        let mut items = drafts_of(group);
        let index = group
            .items
            .iter()
            .position(|i| i.id == request.item_id)
            .unwrap_or_default();
        let mut source = merged_source(&group.items[index], &request.item);
        if request.clear_figure {
            source.figure = None;
        }
        if request.resolved {
            source.doubt = None;
            if source.answer_from == Some(AnswerFrom::Ai) {
                source.answer_from = Some(AnswerFrom::User);
            }
        }
        let item = ItemDraft {
            source,
            ..request.item.clone()
        };
        items[index] = item.clone();
        let problems = validate_items(&group.group, &items);
        if !problems.is_empty() {
            return Err(problems_error(problems));
        }
        let answer_changed = item.answer != group.items[index].answer;
        let old_points = group.group.points;
        if answer_changed && self.repo.exam_grading(exam_id).await? {
            return Err(AppError::ValidationError(GRADING_IN_PROGRESS.to_string()));
        }
        let mut tx = self.repo.begin().await?;
        ExamRepository::update_item_conn(&mut tx, request.item_id, &item).await?;
        ExamRepository::refresh_status_conn(&mut tx, exam_id).await?;
        tx.commit().await?;
        // 改了答案：已交卷的成绩按新答案重算，成绩报告与卷面一致
        if answer_changed {
            ExamAttemptService::new(self.pool.clone(), self.logger.clone())
                .regrade_group(exam_id, group_id, old_points, Some(request.item_id))
                .await?;
        }
        self.get(exam_id).await
    }

    /// 照原卷录入：这几道题核对过了（清掉待核对，AI 给的答案记为学习者确认过）
    pub async fn resolve_items(&self, item_ids: &[Id]) -> AppResult<ExamDetail> {
        let Some(first) = item_ids.first() else {
            return Err(AppError::ValidationError("请选择要确认的题".to_string()));
        };
        let (exam_id, _) = self
            .repo
            .item_owner(*first)
            .await?
            .ok_or_else(|| AppError::NotFound("题目不存在，可能已被删除".to_string()))?;
        let mut tx = self.repo.begin().await?;
        for id in item_ids {
            ExamRepository::resolve_item_conn(&mut tx, *id).await?;
        }
        tx.commit().await?;
        self.logger.info(
            "EXAM",
            &format!("试卷 {exam_id} 确认了 {} 道题", item_ids.len()),
        );
        self.get(exam_id).await
    }

    /// 改一部分的标题、说明与限时（不动题组）
    pub async fn update_section(
        &self,
        request: &UpdateExamSectionRequest,
    ) -> AppResult<ExamDetail> {
        let title = request.title.trim();
        if title.is_empty() {
            return Err(AppError::ValidationError(
                "请填写这一部分的标题".to_string(),
            ));
        }
        let instructions = request
            .instructions
            .as_deref()
            .map(str::trim)
            .filter(|i| !i.is_empty());
        let exam_id = self
            .repo
            .update_section_info(request.section_id, title, instructions)
            .await?
            .ok_or_else(|| AppError::NotFound("这一部分不存在，可能已被删除".to_string()))?;
        self.logger.info(
            "EXAM",
            &format!("试卷 {exam_id} 改了部分 {}", request.section_id),
        );
        self.get(exam_id).await
    }

    /// 改一个题组（不动题目）：题型名称、作答说明、每题分值；可以补听力原文（存成短文挂上）、改插图
    pub async fn update_group(&self, request: &UpdateExamGroupRequest) -> AppResult<ExamDetail> {
        let exam_id = self
            .repo
            .group_exam(request.group_id)
            .await?
            .ok_or_else(|| AppError::NotFound("题组不存在，可能已被删除".to_string()))?;
        let exam = self.get(exam_id).await?;
        let (section, group) = exam
            .sections
            .iter()
            .find_map(|s| {
                s.groups
                    .iter()
                    .find(|g| g.group.id == Some(request.group_id))
                    .map(|g| (s, g))
            })
            .ok_or_else(|| AppError::NotFound("题组不存在，可能已被删除".to_string()))?;
        let mut edited = group.group.clone();
        edited.type_name = request.type_name.trim().to_string();
        edited.instructions = request.instructions.trim().to_string();
        edited.points = request.points;
        let script: Option<Vec<String>> = request
            .script
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| {
                s.lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .flat_map(crate::services::passage_import::split_sentences)
                    .collect()
            });
        if script.is_some() {
            if section.skill != Skill::Listening {
                return Err(AppError::ValidationError(
                    "只有听力题组需要原文".to_string(),
                ));
            }
            // 有了原文，大纲校验里的「听力要有材料」就满足了（下面挂上这篇）
            edited.material = GroupMaterial::Passage { passage_id: 0 };
        }
        let problems = validate_outline(&ExamOutline {
            sections: vec![OutlineSection {
                id: None,
                skill: section.skill,
                title: section.title.clone(),
                instructions: None,
                time_limit_sec: None,
                conversion: None,
                groups: vec![edited.clone()],
            }],
            scale: None,
        });
        if !problems.is_empty() {
            return Err(problems_error(problems));
        }
        let params_changed = match &request.params {
            Some(p) if *p != group.group.params => {
                if p.prototype() != group.group.params.prototype() {
                    return Err(AppError::ValidationError(
                        "题组的作答方式不能在这里换，可以重新录入或重新出题".to_string(),
                    ));
                }
                edited.params = p.clone();
                let problems = validate_items(&edited, &drafts_of(group));
                if !problems.is_empty() {
                    return Err(problems_error(problems));
                }
                true
            }
            _ => false,
        };
        let points_changed = (edited.points - group.group.points).abs() > f64::EPSILON;
        let old_points = group.group.points;
        // 评分任务按开始时读到的分值写分：评分中改分值或参数，评完的分会按旧的算
        if (points_changed || params_changed) && self.repo.exam_grading(exam_id).await? {
            return Err(AppError::ValidationError(GRADING_IN_PROGRESS.to_string()));
        }
        let mut tx = self.repo.begin().await?;
        if params_changed {
            ExamRepository::set_group_params_conn(&mut tx, request.group_id, &edited.params)
                .await?;
        }
        ExamRepository::update_group_info_conn(
            &mut tx,
            request.group_id,
            &edited.type_name,
            &edited.instructions,
            edited.points,
        )
        .await?;
        if let Some(figures) = &request.figures {
            ExamRepository::set_group_figures_conn(&mut tx, request.group_id, figures).await?;
        }
        if let Some(sentences) = script {
            if sentences.len() < 2 {
                return Err(AppError::ValidationError(
                    "听力原文太短，至少两句".to_string(),
                ));
            }
            let passage_id = crate::services::exam_transcription::insert_script_passage(
                &mut tx,
                &exam.summary.title,
                section,
                &group.group.type_name,
                &sentences,
            )
            .await?;
            // 同一段录音的几组（录入时同一个占位 key）一起挂上
            let key = match &group.group.material {
                GroupMaterial::NewPassage { key, .. } => key.clone(),
                _ => None,
            };
            let material = GroupMaterial::Passage { passage_id };
            for g in exam.sections.iter().flat_map(|s| &s.groups) {
                let same = g.group.id == Some(request.group_id)
                    || (key.is_some()
                        && matches!(&g.group.material, GroupMaterial::NewPassage { key: k, .. } if *k == key));
                if !same {
                    continue;
                }
                let id = g.group.id.unwrap_or_default();
                ExamRepository::set_group_material_conn(&mut tx, id, &material).await?;
                // 题目已经录好、只差原文的组：现在可以考了
                if g.status == "failed" && !g.items.is_empty() {
                    ExamRepository::set_group_status_conn(&mut tx, id, "ready", None).await?;
                }
            }
        }
        ExamRepository::refresh_status_conn(&mut tx, exam_id).await?;
        tx.commit().await?;
        self.logger.info(
            "EXAM",
            &format!("试卷 {exam_id} 改了题组 {}", request.group_id),
        );
        if points_changed || params_changed {
            ExamAttemptService::new(self.pool.clone(), self.logger.clone())
                .regrade_group(exam_id, request.group_id, old_points, None)
                .await?;
        }
        self.get(exam_id).await
    }

    /// 题组属于哪份试卷
    pub async fn exam_of_group(&self, group_id: Id) -> AppResult<Id> {
        self.repo
            .group_exam(group_id)
            .await?
            .ok_or_else(|| AppError::NotFound("题组不存在，可能已被删除".to_string()))
    }

    /// 删一组题；部分里没题了连同部分删掉
    pub async fn delete_group(&self, group_id: Id) -> AppResult<ExamDetail> {
        let mut tx = self.repo.begin().await?;
        let (exam_id, section_id) = ExamRepository::delete_group_conn(&mut tx, group_id)
            .await?
            .ok_or_else(|| AppError::NotFound("题组不存在，可能已被删除".to_string()))?;
        if ExamRepository::group_count_conn(&mut tx, section_id).await? == 0 {
            ExamRepository::delete_section_conn(&mut tx, section_id).await?;
        }
        ExamRepository::refresh_status_conn(&mut tx, exam_id).await?;
        tx.commit().await?;
        self.logger
            .info("EXAM", &format!("试卷 {exam_id} 删除了题组 {group_id}"));
        self.get(exam_id).await
    }

    /// 删除试卷（连同部分、题组、题目、作答记录与标签）
    pub async fn delete(&self, id: Id) -> AppResult<()> {
        crate::services::plan_exams::PlanExamService::new(self.pool.clone(), self.logger.clone())
            .check_exam_unused(id)
            .await?;
        if !self.repo.delete(id).await? {
            return Err(AppError::NotFound("试卷不存在，可能已被删除".to_string()));
        }
        self.logger.info("EXAM", &format!("删除试卷 {id}"));
        Ok(())
    }

    /// 删短文前检查：试卷用着时不能删
    pub async fn check_passage_unused(pool: Arc<SqlitePool>, passage_id: Id) -> AppResult<()> {
        let exams = ExamRepository::new(pool)
            .exams_using_passage(passage_id)
            .await?;
        if exams.is_empty() {
            Ok(())
        } else {
            Err(AppError::ValidationError(format!(
                "这篇短文用在试卷「{}」里；先在试卷里换掉这篇再删除",
                exams.join("」「")
            )))
        }
    }
}

#[cfg(test)]
mod tests;
