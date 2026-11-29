//! AI 出卷（plan exam-library B5）：按出卷方向规划结构（写出「它的理解」与大纲），再逐组出题。
//! 缺文章的组先写文章（存进短文库，同 `key` 的几组共用一篇），然后每组按原型出题；
//! 结构由 `crate::exam::validate` 再校验，不合格时把问题交回模型重出一次，仍不合格就把这一组标为出题失败。

use crate::agent::exam_tasks::{self, ItemsSpec};
use crate::agent::AgentPaths;
use crate::error::{AppError, AppResult};
use crate::exam::validate::{validate_items, validate_outline};
use crate::logger::Logger;
use crate::repositories::exam_attempt_repository::ExamAttemptRepository;
use crate::repositories::exam_repository::ExamRepository;
use crate::repositories::passage_repository::{NewPassage, PassageRepository};
use crate::services::agent_settings::{AgentSettingsService, AgentTaskKind};
use crate::services::exam::{outline_of, prototypes, ExamService};
use crate::services::passage_rules::GeneratedPassage;
use crate::services::prompt_profile::PromptProfileService;
use crate::types::common::Id;
use crate::types::exam::{
    ExamDetail, ExamGroupDetail, ExamOutline, ExamScale, GroupMaterial, GroupParams, ItemDraft,
    OutlineSection, SaveExamOutlineRequest,
};
use crate::types::passage::PassageSentence;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::collections::HashMap;
use std::sync::Arc;

/// 修改意见最多几个字
pub const FEEDBACK_MAX: usize = 1000;
/// 用词汇本出题时最多带多少个词
const BOOK_WORDS: i64 = 60;
/// 小题不合格时最多重出几次
const ITEM_RETRIES: usize = 1;
/// 规划没通过 Rust 校验时最多重交几次
const PLAN_RETRIES: usize = 1;

/// `submit_exam_plan` 的参数
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlanSubmission {
    understanding: String,
    #[serde(default)]
    title: Option<String>,
    sections: Vec<OutlineSection>,
    #[serde(default)]
    scale: Option<ExamScale>,
}

/// `submit_exam_passage` 的参数
#[derive(Debug, Deserialize)]
struct PassageSubmission {
    title: String,
    level: String,
    sentences: Vec<PassageSentence>,
}

/// `submit_exam_items` 的参数
#[derive(Debug, Deserialize)]
struct ItemsSubmission {
    params: GroupParams,
    items: Vec<ItemDraft>,
}

fn stop_if_cancelled(cancelled: &impl Fn() -> bool) -> AppResult<()> {
    if cancelled() {
        return Err(AppError::ExternalServiceError(format!(
            "{}：用户取消了本次任务",
            crate::agent::session::CANCELLED
        )));
    }
    Ok(())
}

/// 一部分只有一组题时，部分的说明和题组的作答说明是同一件事，卷面上会出现两遍（真实走查）：
/// 合成一处放到题组上——题组没写说明就用部分的，两边都写了就只留题组的；部分的说明清空
pub(crate) fn merge_single_group_notes(outline: &mut ExamOutline) {
    for s in &mut outline.sections {
        if s.groups.len() != 1 {
            continue;
        }
        let Some(note) = s.instructions.take().filter(|n| !n.trim().is_empty()) else {
            continue;
        };
        let g = &mut s.groups[0];
        if g.instructions.trim().is_empty() {
            g.instructions = note;
        }
    }
}

/// 部分标题去掉末尾写时长 / 题量 / 分值的括号（「阅读（8 分钟，8 题）」→「阅读」）：界面另外显示这些
pub(crate) fn tidy_section_titles(outline: &mut ExamOutline) {
    for s in &mut outline.sections {
        let title = s.title.trim_end();
        let Some(open) = title.rfind(['（', '(']) else {
            continue;
        };
        if !(title.ends_with('）') || title.ends_with(')')) || open == 0 {
            continue;
        }
        let inner = title[open..].to_lowercase();
        // 要有数字：「（第一部分）」「(A)」这类是名称的一部分，留着
        let about_size = inner.chars().any(|c| c.is_ascii_digit())
            && ["分钟", "题", "分", "min", "question", "mark", "point"]
                .iter()
                .any(|w| inner.contains(w));
        if about_size {
            s.title = title[..open].trim_end().to_string();
        }
    }
}

/// 同 `key` 的新文章：只有一组写了说明时，补到其余几组
fn fill_shared_briefs(outline: &mut ExamOutline) {
    let mut briefs: HashMap<String, String> = HashMap::new();
    for g in outline.sections.iter().flat_map(|s| &s.groups) {
        if let GroupMaterial::NewPassage {
            brief,
            key: Some(key),
        } = &g.material
        {
            if !brief.trim().is_empty() {
                briefs.entry(key.clone()).or_insert_with(|| brief.clone());
            }
        }
    }
    for g in outline.sections.iter_mut().flat_map(|s| &mut s.groups) {
        if let GroupMaterial::NewPassage {
            brief,
            key: Some(key),
        } = &mut g.material
        {
            if brief.trim().is_empty() {
                if let Some(b) = briefs.get(key) {
                    *brief = b.clone();
                }
            }
        }
    }
}

/// 题组参数的 JSON（给模型看）
fn params_json(params: &GroupParams) -> String {
    serde_json::to_string(params).unwrap_or_default()
}

pub struct ExamGenerationService {
    pool: Arc<SqlitePool>,
    logger: Arc<Logger>,
    repo: ExamRepository,
}

impl ExamGenerationService {
    pub fn new(pool: Arc<SqlitePool>, logger: Arc<Logger>) -> Self {
        let repo = ExamRepository::new(pool.clone());
        Self { pool, logger, repo }
    }

    fn exams(&self) -> ExamService {
        ExamService::new(self.pool.clone(), self.logger.clone())
    }

    async fn model(&self) -> AppResult<crate::types::AIModelConfig> {
        AgentSettingsService::new(self.pool.clone(), self.logger.clone())
            .model_for(AgentTaskKind::Exam, None)
            .await
    }

    /// 出卷方向里选的素材，写成给模型看的几行（带编号，规划时用 passageId / bookId 引用）
    async fn materials_text(&self, exam: &ExamDetail) -> AppResult<String> {
        let mut lines = Vec::new();
        for m in &exam.direction.materials {
            match m.kind.as_str() {
                "passage" => {
                    if let Some((title, level, words, clip)) =
                        self.repo.passage_summary(m.id).await?
                    {
                        lines.push(format!(
                            "- 短文 passageId={}：《{title}》，水平 {level}，约 {words} 词{}",
                            m.id,
                            if clip {
                                "，视频场景片段（听力可以播原声）"
                            } else {
                                ""
                            }
                        ));
                    }
                }
                "word_book" => {
                    if let Some((title, n)) = self.repo.book_summary(m.id).await? {
                        lines.push(format!("- 词汇本 bookId={}：《{title}》，{n} 个词", m.id));
                    }
                }
                _ => {}
            }
        }
        Ok(lines.join("\n"))
    }

    /// AI 规划：写出「它的理解」与大纲，整体替换这份试卷的结构（题目清空，等出题）。
    /// 有 `feedback` 且已有规划时，在上一版的基础上按意见改
    pub async fn plan(
        &self,
        exam_id: Id,
        feedback: Option<&str>,
        paths: &AgentPaths,
        cancelled: impl Fn() -> bool,
    ) -> AppResult<ExamDetail> {
        let exam = self.exams().get(exam_id).await?;
        let feedback = feedback.map(str::trim).filter(|f| !f.is_empty());
        if feedback.is_some_and(|f| f.chars().count() > FEEDBACK_MAX) {
            return Err(AppError::ValidationError(format!(
                "修改意见最多 {FEEDBACK_MAX} 个字"
            )));
        }
        let previous = if feedback.is_some() && !exam.sections.is_empty() {
            let outline = outline_of(&exam.sections, exam.scale.clone());
            Some(format!(
                "你的理解：\n{}\n\n大纲：\n{}",
                exam.understanding.as_deref().unwrap_or(""),
                serde_json::to_string_pretty(&strip_ids(&outline)).unwrap_or_default()
            ))
        } else {
            None
        };
        let profile = PromptProfileService::load(&self.pool).await?;
        let model = self.model().await?;
        let materials = self.materials_text(&exam).await?;
        let prototypes_text = exam_tasks::prototypes_text(&prototypes());
        // 工具校验过一遍；Rust 校验（`exam::validate`）仍不过时把问题交回模型重交，和出题一样
        let mut problems = String::new();
        let mut planned = None;
        for attempt in 0..=PLAN_RETRIES {
            let message = exam_tasks::plan_message(
                &exam.direction,
                &materials,
                previous.as_deref().map(|p| (p, feedback.unwrap_or(""))),
                &prototypes_text,
                &problems,
            );
            let details = exam_tasks::run_submit(
                paths,
                &exam_tasks::exam_plan_task(&profile),
                &model,
                &message,
                "submit_exam_plan",
                &self.logger,
                &cancelled,
                "没有规划出试卷结构，请再试一次",
            )
            .await?;
            stop_if_cancelled(&cancelled)?;
            let submission: PlanSubmission = match serde_json::from_value(details) {
                Ok(s) => s,
                Err(e) => {
                    problems = format!("提交的格式不对：{e}");
                    continue;
                }
            };
            let mut outline = ExamOutline {
                sections: submission.sections,
                scale: submission.scale,
            };
            fill_shared_briefs(&mut outline);
            merge_single_group_notes(&mut outline);
            tidy_section_titles(&mut outline);
            let found = validate_outline(&outline);
            if found.is_empty() {
                planned = Some((outline, submission.understanding, submission.title));
                break;
            }
            self.logger.warn(
                "EXAM",
                &format!("试卷 {exam_id} 的规划没通过校验（第 {} 次）", attempt + 1),
                Some(&found.join("；")),
            );
            problems = found.join("\n");
        }
        let Some((outline, understanding, title)) = planned else {
            return Err(AppError::ExternalServiceError(format!(
                "规划的结构有问题：{}",
                problems.lines().collect::<Vec<_>>().join("；")
            )));
        };
        self.exams()
            .save_outline(&SaveExamOutlineRequest { exam_id, outline })
            .await?;
        // 名字还是默认的（没自己改过）时用规划起的
        let default_title = crate::services::exam::default_title(&exam.direction);
        let title = title
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty() && t.chars().count() <= crate::services::exam::TITLE_MAX)
            .filter(|_| exam.summary.title == default_title);
        let mut tx = self.repo.begin().await?;
        ExamRepository::set_plan_meta_conn(
            &mut tx,
            exam_id,
            understanding.trim(),
            Some(model.display_name.as_str()),
            title,
        )
        .await?;
        tx.commit().await?;
        self.logger.info(
            "EXAM",
            &format!(
                "AI 规划了试卷 {exam_id}{}",
                if feedback.is_some() {
                    "（按修改意见）"
                } else {
                    ""
                }
            ),
        );
        self.exams().get(exam_id).await
    }

    /// 出题：先写缺的文章，再逐组出题。`group_ids` 为空时出全部还没出好的组。
    /// 每组的结果单独保存；有组失败不影响其它组。返回 `{ ready, failed }`
    pub async fn generate(
        &self,
        exam_id: Id,
        group_ids: &[Id],
        paths: &AgentPaths,
        cancelled: impl Fn() -> bool,
        on_progress: impl Fn(u64, u64, String),
    ) -> AppResult<Value> {
        let exam = self.exams().get(exam_id).await?;
        let targets: Vec<Id> = exam
            .sections
            .iter()
            .flat_map(|s| &s.groups)
            .filter(|g| {
                let id = g.group.id.unwrap_or_default();
                if group_ids.is_empty() {
                    g.status != "ready"
                } else {
                    group_ids.contains(&id)
                }
            })
            .filter_map(|g| g.group.id)
            .collect();
        if targets.is_empty() {
            return Err(AppError::ValidationError("没有要出题的题组".to_string()));
        }
        let profile = PromptProfileService::load(&self.pool).await?;
        let model = self.model().await?;
        self.repo
            .set_model_name(exam_id, &model.display_name)
            .await?;

        // ---- 1. 写文章：同 key 的几组共用一篇 ----
        let mut writes: Vec<(String, Vec<Id>)> = Vec::new();
        for s in &exam.sections {
            for g in &s.groups {
                let id = g.group.id.unwrap_or_default();
                if !targets.contains(&id) {
                    continue;
                }
                if let GroupMaterial::NewPassage { key, .. } = &g.group.material {
                    let k = key.clone().unwrap_or_else(|| format!("group-{id}"));
                    match writes.iter_mut().find(|(wk, _)| *wk == k) {
                        Some((_, ids)) => ids.push(id),
                        None => writes.push((k, vec![id])),
                    }
                }
            }
        }
        // 同 key、这次不出题的组也指向同一篇（重出一组时文章不再写一遍）
        let total = (writes.len() + targets.len()) as u64;
        let mut done = 0u64;
        let mut failed: Vec<(Id, String)> = Vec::new();
        for (key, ids) in &writes {
            stop_if_cancelled(&cancelled)?;
            on_progress(done, total, "写材料".to_string());
            match self
                .write_passage(&exam, key, ids, paths, &model, &profile, &cancelled)
                .await
            {
                Ok(passage_id) => {
                    let mut tx = self.repo.begin().await?;
                    let material = GroupMaterial::Passage { passage_id };
                    for g in exam.sections.iter().flat_map(|s| &s.groups) {
                        let shares = matches!(&g.group.material, GroupMaterial::NewPassage { key: Some(k), .. } if k == key)
                            || ids.contains(&g.group.id.unwrap_or_default());
                        if shares {
                            ExamRepository::set_group_material_conn(
                                &mut tx,
                                g.group.id.unwrap_or_default(),
                                &material,
                            )
                            .await?;
                        }
                    }
                    tx.commit().await?;
                }
                Err(e) if is_cancel(&e) => return Err(e),
                Err(e) => {
                    for id in ids {
                        failed.push((*id, format!("没能写出材料：{}", e.user_message())));
                    }
                }
            }
            done += 1;
        }

        // ---- 2. 逐组出题（材料已换成短文库里的那篇） ----
        let exam = self.exams().get(exam_id).await?;
        let mut ready = 0usize;
        for s in &exam.sections {
            for g in &s.groups {
                let id = g.group.id.unwrap_or_default();
                if !targets.contains(&id) {
                    continue;
                }
                stop_if_cancelled(&cancelled)?;
                on_progress(done, total, format!("出题：{}", g.group.type_name));
                if let Some((_, reason)) = failed.iter().find(|(fid, _)| *fid == id) {
                    self.mark_failed(exam_id, id, reason).await?;
                } else {
                    match self
                        .generate_group(&exam, s, g, paths, &model, &profile, &cancelled)
                        .await
                    {
                        Ok(()) => ready += 1,
                        Err(e) if is_cancel(&e) => return Err(e),
                        Err(e) => {
                            let reason = e.user_message();
                            self.mark_failed(exam_id, id, &reason).await?;
                            failed.push((id, reason));
                        }
                    }
                }
                done += 1;
            }
        }
        on_progress(total, total, "完成".to_string());
        self.logger.info(
            "EXAM",
            &format!(
                "试卷 {exam_id} 出题结束：{ready} 组出好，{} 组失败",
                failed.len()
            ),
        );
        if ready == 0 {
            let reason = failed
                .first()
                .map(|(_, r)| r.clone())
                .unwrap_or_else(|| "没有出好的题组".to_string());
            return Err(AppError::ExternalServiceError(reason));
        }
        Ok(json!({ "examId": exam_id, "ready": ready, "failed": failed.len() }))
    }

    async fn mark_failed(&self, exam_id: Id, group_id: Id, reason: &str) -> AppResult<()> {
        let mut tx = self.repo.begin().await?;
        ExamRepository::set_group_status_conn(&mut tx, group_id, "failed", Some(reason)).await?;
        ExamRepository::refresh_status_conn(&mut tx, exam_id).await?;
        tx.commit().await?;
        Ok(())
    }

    /// 写一篇新文章存进短文库，返回短文编号
    #[allow(clippy::too_many_arguments)]
    async fn write_passage(
        &self,
        exam: &ExamDetail,
        key: &str,
        ids: &[Id],
        paths: &AgentPaths,
        model: &crate::types::AIModelConfig,
        profile: &crate::prompts::PromptProfile,
        cancelled: &impl Fn() -> bool,
    ) -> AppResult<Id> {
        let mut section_title = String::new();
        let mut skill = "";
        let mut brief = String::new();
        let mut groups = Vec::new();
        for s in &exam.sections {
            for g in &s.groups {
                let same = matches!(&g.group.material, GroupMaterial::NewPassage { key: Some(k), .. } if k == key)
                    || ids.contains(&g.group.id.unwrap_or_default());
                if !same {
                    continue;
                }
                if section_title.is_empty() {
                    section_title = s.title.clone();
                    skill = s.skill.label();
                }
                if let GroupMaterial::NewPassage { brief: b, .. } = &g.group.material {
                    if brief.is_empty() && !b.trim().is_empty() {
                        brief = b.clone();
                    }
                }
                groups.push(format!(
                    "- {}（{}，{} 题）{}",
                    g.group.type_name,
                    g.group.params.prototype().label(),
                    g.group.count,
                    g.group
                        .brief
                        .as_deref()
                        .map(|b| format!("：{b}"))
                        .unwrap_or_default()
                ));
            }
        }
        let message = exam_tasks::passage_message(
            &exam.direction,
            &section_title,
            skill,
            &brief,
            &groups.join("\n"),
        );
        let details = exam_tasks::run_submit(
            paths,
            &exam_tasks::exam_passage_task(profile),
            model,
            &message,
            "submit_exam_passage",
            &self.logger,
            cancelled,
            "没有写出材料，请再试一次",
        )
        .await?;
        let sub: PassageSubmission = serde_json::from_value(details)
            .map_err(|e| AppError::ExternalServiceError(format!("材料的格式不对：{e}")))?;
        let sentences: Vec<PassageSentence> = sub
            .sentences
            .into_iter()
            .filter(|s| !s.en.trim().is_empty())
            .collect();
        if sentences.len() < 2 {
            return Err(AppError::ExternalServiceError("写出的材料太短".to_string()));
        }
        let word_count = crate::services::passage_rules::english_word_count(&sentences);
        let level = match sub.level.trim().to_lowercase().as_str() {
            l @ ("a1" | "a2" | "b1" | "b2") => l.to_string(),
            "c1" | "c2" => "b2".to_string(),
            _ => "b1".to_string(),
        };
        let generated = GeneratedPassage {
            title: sub.title.trim().to_string(),
            sentences,
            target_words: Vec::new(),
            word_count,
            tags: Vec::new(),
        };
        let scene = format!(
            "为试卷《{}》写的{}材料：{}",
            exam.summary.title,
            skill,
            brief.trim()
        );
        let mut tx = self.pool.begin().await?;
        let id = PassageRepository::insert_passage_conn(
            &mut tx,
            &NewPassage {
                origin: "generated",
                source_label: Some(&format!("试卷《{}》", exam.summary.title)),
                scene: Some(&scene),
                level: &level,
                sources: &[],
                model_name: Some(model.display_name.as_str()),
                prompt_fingerprint: None,
            },
            &generated,
        )
        .await?;
        tx.commit().await?;
        self.logger.info(
            "EXAM",
            &format!(
                "试卷 {} 写了材料《{}》，存为短文 {id}",
                exam.summary.id, generated.title
            ),
        );
        Ok(id)
    }

    /// 出一组题：材料 → 模型出题 → 校验（不合格把问题交回去重出一次）→ 保存
    #[allow(clippy::too_many_arguments)]
    async fn generate_group(
        &self,
        exam: &ExamDetail,
        section: &crate::types::exam::ExamSectionDetail,
        group: &ExamGroupDetail,
        paths: &AgentPaths,
        model: &crate::types::AIModelConfig,
        profile: &crate::prompts::PromptProfile,
        cancelled: &impl Fn() -> bool,
    ) -> AppResult<()> {
        let material = self.material_text(&group.group.material).await?;
        let prototypes = exam_tasks::prototypes_text(&prototypes());
        let mut feedback = String::new();
        for attempt in 0..=ITEM_RETRIES {
            let params = params_json(&group.group.params);
            let message = exam_tasks::items_message(&ItemsSpec {
                direction: &exam.direction,
                section: &section.title,
                skill: section.skill.label(),
                type_name: &group.group.type_name,
                prototype: group.group.params.prototype().as_str(),
                count: group.group.count,
                instructions: &group.group.instructions,
                brief: group.group.brief.as_deref().unwrap_or(""),
                params: &params,
                material: &material,
                feedback: &feedback,
                prototypes: &prototypes,
            });
            let details = exam_tasks::run_submit(
                paths,
                &exam_tasks::exam_items_task(profile),
                model,
                &message,
                "submit_exam_items",
                &self.logger,
                cancelled,
                "没有出好这组题，请再试一次",
            )
            .await?;
            let sub: ItemsSubmission = match serde_json::from_value(details) {
                Ok(s) => s,
                Err(e) => {
                    feedback = format!("提交的格式不对：{e}");
                    continue;
                }
            };
            let problems = check_group(section, group, &sub);
            if problems.is_empty() {
                let detach = self
                    .layout_is_the_material(section, group, &sub.params)
                    .await?;
                let mut tx = self.repo.begin().await?;
                let id = group.group.id.unwrap_or_default();
                if detach {
                    // 整篇挖空：文章就是版式，不再另外显示材料（否则重复或露出答案）
                    ExamRepository::set_group_material_conn(&mut tx, id, &GroupMaterial::None)
                        .await?;
                    self.logger.info(
                        "EXAM",
                        &format!("题组 {id} 的版式就是整篇材料，去掉单独显示的材料"),
                    );
                }
                ExamRepository::set_group_generated_conn(&mut tx, id, &sub.params).await?;
                ExamRepository::replace_items_conn(&mut tx, id, &sub.items).await?;
                ExamRepository::refresh_status_conn(&mut tx, exam.summary.id).await?;
                tx.commit().await?;
                return Ok(());
            }
            self.logger.warn(
                "EXAM",
                &format!(
                    "题组 {} 出的题没通过校验（第 {} 次）",
                    group.group.id.unwrap_or_default(),
                    attempt + 1
                ),
                Some(&problems.join("；")),
            );
            feedback = problems.join("\n");
        }
        Err(AppError::ExternalServiceError(format!(
            "出的题没通过检查：{}",
            feedback.lines().next().unwrap_or("")
        )))
    }

    /// 阅读等非听力题组：填空版式照抄了材料原文时，材料不该再单独显示。
    /// 听力的材料是录音（不显示原文），版式用原句挖空是正常的听写题，不算
    async fn layout_is_the_material(
        &self,
        section: &crate::types::exam::ExamSectionDetail,
        group: &ExamGroupDetail,
        params: &GroupParams,
    ) -> AppResult<bool> {
        let (
            GroupParams::Fill {
                layout: Some(layout),
                ..
            },
            GroupMaterial::Passage { passage_id },
        ) = (params, &group.group.material)
        else {
            return Ok(false);
        };
        if section.skill == crate::types::exam::Skill::Listening {
            return Ok(false);
        }
        let Some(brief) = ExamAttemptRepository::new(self.pool.clone())
            .passage_brief(*passage_id)
            .await?
        else {
            return Ok(false);
        };
        Ok(crate::exam::validate::layout_repeats_material(
            layout,
            &brief.sentences,
        ))
    }

    /// 出题用的材料文字
    async fn material_text(&self, material: &GroupMaterial) -> AppResult<String> {
        Ok(match material {
            GroupMaterial::Passage { passage_id } => {
                let brief = ExamAttemptRepository::new(self.pool.clone())
                    .passage_brief(*passage_id)
                    .await?
                    .ok_or_else(|| {
                        AppError::NotFound("题组用的短文不存在，可能已被删除".to_string())
                    })?;
                let lines: Vec<String> = brief
                    .sentences
                    .iter()
                    .enumerate()
                    .map(|(i, s)| format!("{}. {s}", i + 1))
                    .collect();
                format!(
                    "《{}》{}\n{}",
                    brief.title,
                    if brief.is_clip {
                        "（视频场景片段的台词）"
                    } else {
                        ""
                    },
                    lines.join("\n")
                )
            }
            GroupMaterial::WordBook { book_id } => {
                let words = self.repo.book_words(*book_id, BOOK_WORDS).await?;
                if words.is_empty() {
                    return Err(AppError::ValidationError(
                        "题组用的词汇本里没有词".to_string(),
                    ));
                }
                let lines: Vec<String> = words.iter().map(|(w, m)| format!("- {w}：{m}")).collect();
                format!("词汇本里的词（从中选词出题）：\n{}", lines.join("\n"))
            }
            GroupMaterial::NewPassage { .. } => {
                return Err(AppError::ValidationError(
                    "这组题的材料还没写好".to_string(),
                ))
            }
            GroupMaterial::None => String::new(),
        })
    }
}

/// 出题结果校验：参数按原型合格（放回这一部分里看）、小题合格、原型不能换
fn check_group(
    section: &crate::types::exam::ExamSectionDetail,
    group: &ExamGroupDetail,
    sub: &ItemsSubmission,
) -> Vec<String> {
    let mut problems = Vec::new();
    if sub.params.prototype() != group.group.params.prototype() {
        problems.push(format!(
            "这组只能用「{}」原型",
            group.group.params.prototype().as_str()
        ));
        return problems;
    }
    let mut g = group.group.clone();
    g.params = sub.params.clone();
    let outline = ExamOutline {
        sections: vec![OutlineSection {
            id: None,
            skill: section.skill,
            title: section.title.clone(),
            instructions: None,
            time_limit_sec: None,
            conversion: None,
            groups: vec![g.clone()],
        }],
        scale: None,
    };
    problems.extend(validate_outline(&outline));
    problems.extend(validate_items(&g, &sub.items));
    problems
}

fn is_cancel(e: &AppError) -> bool {
    e.to_string().contains(crate::agent::session::CANCELLED)
}

/// 给模型看的上一版大纲：去掉编号与来源
fn strip_ids(outline: &ExamOutline) -> ExamOutline {
    let mut o = outline.clone();
    for s in &mut o.sections {
        s.id = None;
        for g in &mut s.groups {
            g.id = None;
            g.source_set_id = None;
        }
    }
    o
}

#[cfg(test)]
mod real_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_new_passages_get_the_brief_from_their_key() {
        let mut outline: ExamOutline = serde_json::from_value(json!({
            "sections": [{ "skill": "reading", "title": "R", "groups": [
                { "typeName": "A", "params": { "prototype": "select" }, "count": 1, "points": 1,
                  "material": { "source": "new_passage", "brief": "700 words about bees", "key": "p1" } },
                { "typeName": "B", "params": { "prototype": "select" }, "count": 1, "points": 1,
                  "material": { "source": "new_passage", "key": "p1" } }
            ] }]
        }))
        .unwrap();
        fill_shared_briefs(&mut outline);
        assert_eq!(
            outline.sections[0].groups[1].material,
            GroupMaterial::NewPassage {
                brief: "700 words about bees".into(),
                key: Some("p1".into())
            }
        );
    }

    /// 规划时匹配题的选项池可以先不写（跟着文章走，出题时写）：真实模型这样交过，解析不能失败
    #[test]
    fn match_group_without_bank_parses_at_planning() {
        let sub: PlanSubmission = serde_json::from_value(json!({
            "understanding": "一篇阅读",
            "sections": [{ "skill": "reading", "title": "R", "groups": [
                { "typeName": "段落信息匹配", "instructions": "", "params": { "prototype": "match", "reuse": false },
                  "count": 3, "points": 1, "material": { "source": "new_passage", "brief": "家庭对话", "key": "p" } }
            ] }]
        }))
        .unwrap();
        let outline = ExamOutline {
            sections: sub.sections,
            scale: None,
        };
        assert!(validate_outline(&outline).is_empty());
    }

    #[test]
    fn plan_submission_from_the_tool_parses_into_an_outline() {
        let sub: PlanSubmission = serde_json::from_value(json!({
            "understanding": "两部分",
            "sections": [{ "skill": "writing", "title": "W", "timeLimitSec": 1800, "groups": [
                { "typeName": "Essay", "instructions": "Write 250 words.", "params": { "prototype": "write",
                  "rubric": { "criteria": [{ "name": "TR", "max": 9 }] } }, "count": 1, "points": 9,
                  "material": { "source": "none" } }
            ] }],
            "scale": { "label": "Band", "aggregate": { "kind": "linear", "max": 9 } }
        }))
        .unwrap();
        let outline = ExamOutline {
            sections: sub.sections,
            scale: sub.scale,
        };
        assert!(validate_outline(&outline).is_empty());
    }

    /// 回归（走查）：一部分只有一组题时，部分说明和题组说明在卷面上重复，合成一处放到题组上
    #[test]
    fn a_single_group_section_keeps_one_note() {
        let sub: PlanSubmission = serde_json::from_value(json!({
            "understanding": "两部分",
            "sections": [
                { "skill": "writing", "title": "书面表达", "instructions": "根据提示写一段话，约 30 词。", "groups": [
                    { "typeName": "书面表达", "instructions": "Write a short paragraph. 约 30 词。", "params": { "prototype": "write",
                      "rubric": { "criteria": [{ "name": "内容", "max": 5 }] } }, "count": 1, "points": 5, "material": { "source": "none" } }
                ] },
                { "skill": "writing", "title": "翻译", "instructions": "把下面的句子译成英文。", "groups": [
                    { "typeName": "句子翻译", "instructions": "", "params": { "prototype": "write",
                      "rubric": { "criteria": [{ "name": "准确", "max": 2 }] } }, "count": 2, "points": 2, "material": { "source": "none" } }
                ] }
            ]
        }))
        .unwrap();
        let mut outline = ExamOutline {
            sections: sub.sections,
            scale: None,
        };
        merge_single_group_notes(&mut outline);
        assert_eq!(outline.sections[0].instructions, None);
        assert_eq!(
            outline.sections[0].groups[0].instructions,
            "Write a short paragraph. 约 30 词。"
        );
        // 题组没写说明：用部分的
        assert_eq!(outline.sections[1].instructions, None);
        assert_eq!(
            outline.sections[1].groups[0].instructions,
            "把下面的句子译成英文。"
        );
    }

    /// 回归（走查）：部分标题带着「（8 分钟，8 题）」，和界面另外显示的时长题量重复
    #[test]
    fn section_titles_drop_size_notes() {
        let mut outline = ExamOutline {
            sections: [
                "阅读（8 分钟，8 题）",
                "Writing (2 questions)",
                "第一部分（听力）",
                "Part (A)",
                "口语",
            ]
            .iter()
            .map(|t| {
                serde_json::from_value(json!({ "skill": "reading", "title": t, "groups": [] }))
                    .unwrap()
            })
            .collect(),
            scale: None,
        };
        tidy_section_titles(&mut outline);
        let titles: Vec<&str> = outline.sections.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(
            titles,
            vec!["阅读", "Writing", "第一部分（听力）", "Part (A)", "口语"]
        );
    }
}
