//! 试卷（模拟考试）：看原型说明、建卷、改出卷方向、拼大纲、复制已有题组、改题、删除。
//! AI 规划 / 出题 / 分析样卷是后台任务（结束时通知对话）；成绩、计划里的模拟考试也在这里。
//! 与界面同一组命令（`handlers/exam*.rs`）；收进来的试卷以素材卡片（`redlark.output`，kind exam）显示。

use super::*;
use crate::types::exam::{
    AddExamQuestionSetRequest, CreateExamRequest, ExamDetail, ExamDirection, ExamOutline,
    ItemDraft, SaveExamOutlineRequest, Skill, UpdateExamDirectionRequest, UpdateExamInfoRequest,
    UpdateExamItemRequest,
};

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ListExamsArgs {
    /// Text in the title or the referenced exam
    #[serde(default)]
    pub search: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ExamArgs {
    /// Exam id (from list_exams)
    pub exam_id: i64,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ExamDirectionArgs {
    /// The exam to model it on, in the learner's words, e.g. "IELTS Academic", "大学英语四级", "江苏中考". Leave empty to design from the level and requirements alone
    #[serde(default)]
    pub exam_style: Option<String>,
    /// Skills to test: reading / listening / writing / speaking / language (vocabulary, grammar, cloze)
    pub skills: Vec<String>,
    /// Difficulty in words, e.g. "a bit easier than the real exam"
    #[serde(default)]
    pub difficulty: Option<String>,
    /// Topic of the materials
    #[serde(default)]
    pub topic: Option<String>,
    /// Other requirements: duration, number of questions, focus
    #[serde(default)]
    pub requirements: Option<String>,
    /// The learner's own materials to use first: passages / scene clips (list_passages, list_clips) and word books
    #[serde(default)]
    pub materials: Vec<ExamMaterialArg>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ExamMaterialArg {
    /// passage (a passage or a scene clip, from list_passages / list_clips) / word_book
    pub kind: String,
    pub id: i64,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CreateExamArgs {
    /// Title; empty = named after the referenced exam
    #[serde(default)]
    pub title: Option<String>,
    #[serde(flatten)]
    pub direction: ExamDirectionArgs,
    /// Copy the structure (sections and question groups, not the questions) of this exam
    #[serde(default)]
    pub copy_from_exam_id: Option<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct UpdateExamDirectionArgs {
    pub exam_id: i64,
    #[serde(flatten)]
    pub direction: ExamDirectionArgs,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RenameExamArgs {
    pub exam_id: i64,
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    /// Exam duration in minutes (one countdown for the whole paper); 0 = no time limit; omit to keep it
    #[serde(default)]
    pub time_limit_minutes: Option<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaveExamOutlineArgs {
    pub exam_id: i64,
    /// The whole outline: { "sections": [ { "id"?, "skill", "title", "instructions"?, "timeLimitSec"?, "conversion"?, "groups": [ { "id"?, "typeName", "instructions", "params", "count", "points", "material"?, "brief"?, "plays"? } ] } ], "scale"? }. Keep the ids from get_exam for sections and groups you keep (their questions stay when still valid); omit ids for new ones. Sections or groups left out are deleted with their questions. params follow exam_prototypes. material: {"source":"none"} | {"source":"passage","passageId":N} | {"source":"new_passage","brief":"what to write"} | {"source":"word_book","bookId":N}. conversion: {"kind":"linear","max":N} | {"kind":"table","steps":[{"min":0.9,"value":8}, …, {"min":0,"value":3}]}. scale: {"label":"…","aggregate":{"kind":"sum"} | {"kind":"average","roundTo":0.5} | {"kind":"linear","max":100}}
    pub outline: Value,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct AddExamQuestionSetArgs {
    pub exam_id: i64,
    /// Question set id (from get_passage / list_passages)
    pub set_id: i64,
    /// Section to put it in; empty = a new section by the set's practice mode
    #[serde(default)]
    pub section_id: Option<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct UpdateExamItemArgs {
    /// Question id (from get_exam)
    pub item_id: i64,
    /// { "content": {...}, "answer": {...}, "explanation"?: "…" } in the group's prototype, see exam_prototypes
    pub item: Value,
    /// Transcribed exams: true when the learner has told you the correct content and you fixed it from that — clears the "to check" mark (doubt) and records the answer as confirmed
    #[serde(default)]
    pub resolved: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct TranscribeExamArgs {
    /// File names of attachments in this conversation (PDF, scanned images, photos, Word), as shown in 〔附件：…〕, in page order
    pub files: Vec<String>,
    /// Exam title; empty = the title printed on the paper
    #[serde(default)]
    pub title: Option<String>,
    /// What the learner said about the paper, e.g. "the answers are on the last page", "skip page 3"
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RetranscribeArgs {
    pub exam_id: i64,
    /// Question groups to copy again from the original paper (ids from get_exam)
    pub group_ids: Vec<i64>,
    /// What was wrong, in the learner's words, e.g. "question 5 options are mixed up"
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ConfirmExamItemsArgs {
    /// Question ids (from get_exam) the learner checked against the original paper and confirmed as correct
    pub item_ids: Vec<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PlanExamArgs {
    pub exam_id: i64,
    /// The learner's correction after reading your understanding (e.g. "TOEFL reading changed in 2026 to …"); empty = plan from the direction
    #[serde(default)]
    pub feedback: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct GenerateExamArgs {
    pub exam_id: i64,
    /// Only these question groups (ids from get_exam); empty = every group without questions
    #[serde(default)]
    pub group_ids: Vec<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct AnalyzeSampleArgs {
    pub exam_id: i64,
    /// File names of attachments in this conversation (PDF, images, Word), as shown in 〔附件：…〕
    pub files: Vec<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ExamAttemptArgs {
    /// Attempt id (from exam_results)
    pub attempt_id: i64,
    /// Only the questions that lost points (to go through mistakes)
    #[serde(default)]
    pub wrong_only: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ExamAttemptIdArgs {
    /// Attempt id (from exam_results)
    pub attempt_id: i64,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct GetExamArgs {
    /// Exam id (from list_exams)
    pub exam_id: i64,
    /// true = only the structure (sections, groups, status, counts) without the questions; enough to talk about or change the outline
    #[serde(default)]
    pub outline_only: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct AddExamToPlanArgs {
    pub plan_id: i64,
    pub exam_id: i64,
    /// Local date YYYY-MM-DD, not before today
    pub date: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RemoveExamFromPlanArgs {
    pub plan_id: i64,
    pub exam_id: i64,
}

/// 素材卡片：一份试卷
fn exam_card(exam: &ExamDetail, job: Option<&str>) -> Value {
    let mut card = json!({ "kind": "exam", "id": exam.summary.id, "title": exam.summary.title,
        "meta": format!("{} 个部分 · {} 题", exam.summary.section_count, exam.summary.item_count) });
    if let Some(job) = job {
        card["jobId"] = json!(job);
    }
    card
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ExamGroupArgs {
    /// Question group id (from get_exam)
    pub group_id: i64,
}

impl ExamDirectionArgs {
    fn to_direction(&self) -> Result<ExamDirection, String> {
        let mut skills = Vec::new();
        for s in &self.skills {
            let skill: Skill = serde_json::from_value(json!(s.trim().to_lowercase()))
                .map_err(|_| format!("unknown skill \"{s}\"; use reading / listening / writing / speaking / language"))?;
            skills.push(skill);
        }
        Ok(ExamDirection {
            exam_style: self.exam_style.clone(),
            skills,
            difficulty: self.difficulty.clone(),
            topic: self.topic.clone(),
            requirements: self.requirements.clone(),
            sample: None,
            materials: self
                .materials
                .iter()
                .map(|m| crate::types::exam::DirectionMaterial {
                    kind: m.kind.trim().to_string(),
                    id: m.id,
                })
                .collect(),
        })
    }
}

/// 给模型看的试卷：结构、状态、题目（含答案）
fn exam_data(exam: &ExamDetail) -> Value {
    exam_view(exam, true)
}

/// 给模型看的试卷；不带题目时只给结构（每组只留题数），长卷子不用整份读进来
fn exam_view(exam: &ExamDetail, with_items: bool) -> Value {
    let sections = if with_items {
        serde_json::to_value(&exam.sections).unwrap_or_default()
    } else {
        let mut sections = exam.sections.clone();
        for group in sections.iter_mut().flat_map(|s| s.groups.iter_mut()) {
            group.items.clear();
        }
        serde_json::to_value(&sections).unwrap_or_default()
    };
    json!({
        "id": exam.summary.id,
        "title": exam.summary.title,
        "status": exam.summary.status,
        "direction": exam.direction,
        "understanding": exam.understanding,
        "totalScore": exam.summary.total_score,
        "timeLimitSec": exam.summary.time_limit_sec,
        "scale": exam.scale,
        // 照原卷录入：来源、录入说明、要核对的（每道题的 source 里有原题号、doubt 待核对、answerFrom 答案来源）
        "origin": exam.summary.origin,
        "sourceNote": exam.source_note,
        "sourcePages": exam.source_pages,
        "toCheck": exam.sections.iter().flat_map(|s| &s.groups).flat_map(|g| &g.items).filter(|i| i.source.doubt.is_some()).count(),
        "sections": sections,
    })
}

/// 一次模拟考试的作答，按试卷的顺序逐题：题目、学习者的回答、得分、标准答案与解析、主观题评语。
/// 作答里只有题目编号，题目内容取自试卷（考完后改过的题按现在的内容）
fn attempt_view(
    attempt: &crate::types::exam::ExamAttempt,
    exam: &ExamDetail,
    wrong_only: bool,
) -> Value {
    let mut number = 0;
    let sections: Vec<Value> = exam
        .sections
        .iter()
        .map(|section| {
            let score = attempt
                .brief
                .sections
                .iter()
                .find(|s| s.section_id == section.id);
            let elapsed = attempt
                .section_elapsed
                .get(&section.id.to_string())
                .copied()
                .unwrap_or(0);
            let groups: Vec<Value> = section
                .groups
                .iter()
                .filter_map(|group| {
                    let items: Vec<Value> = group
                        .items
                        .iter()
                        .filter_map(|item| {
                            number += 1;
                            let response = attempt.responses.iter().find(|r| r.item_id == item.id);
                            let answer = attempt.answers.iter().find(|a| a.item_id == item.id);
                            let score = response.and_then(|r| r.score);
                            let max = response
                                .and_then(|r| r.max_score)
                                .unwrap_or(group.group.points);
                            if wrong_only && score.is_some_and(|s| s >= max) {
                                return None;
                            }
                            Some(json!({
                                "n": item.source.label.clone().unwrap_or_else(|| number.to_string()),
                                "content": item.content,
                                "response": response.map(|r| &r.response),
                                "score": score,
                                "max": max,
                                "answer": answer.map(|a| &a.answer),
                                "explanation": answer.and_then(|a| a.explanation.as_ref()),
                                "reference": answer.and_then(|a| a.reference.as_ref()),
                                "feedback": response.and_then(|r| r.feedback.as_ref()),
                            }))
                        })
                        .collect();
                    (!items.is_empty()).then(|| {
                        json!({ "typeName": group.group.type_name, "instructions": group.group.instructions,
                                "params": group.group.params, "items": items })
                    })
                })
                .collect();
            json!({ "title": section.title, "skill": section.skill,
                    "score": score.map(|s| s.raw), "full": score.map(|s| s.full), "converted": score.and_then(|s| s.converted),
                    "minutes": (elapsed as f64 / 60000.0).round(), "groups": groups })
        })
        .collect();
    json!({
        "id": attempt.brief.id,
        "exam": exam.summary.title,
        "status": attempt.brief.status,
        "inPlan": attempt.brief.plan_id.is_some(),
        "score": attempt.brief.score,
        "total": attempt.brief.total,
        "reported": attempt.brief.reported,
        "submittedAt": attempt.brief.submitted_at,
        "gradingError": attempt.grading_error,
        "note": "select answers and responses are option indexes (0-based)",
        "sections": sections,
    })
}

#[tool_router(router = exams_router, vis = "pub(super)")]
impl PinduTools {
    #[tool(
        description = "How exam questions are represented: the 6 answer prototypes (select / match / fill / order / write / speak), what each params field means, and a valid example of group params and of one question. Every question type of any exam (e.g. IELTS Matching Headings = match, CET banked cloze = fill with a bank) must be expressed with one of them. Read this before save_exam_outline or update_exam_item.",
        annotations(read_only_hint = true)
    )]
    async fn exam_prototypes(&self) -> Result<CallToolResult, ErrorData> {
        let data = serde_json::to_value(crate::services::exam::prototypes()).unwrap_or_default();
        done(data, "看了试卷的作答方式".to_string(), None)
    }

    #[tool(
        description = "List the learner's mock exams (id, title, origin generated = written by AI / transcribed = copied from a paper, referenced exam, skills, status draft / ready, sections, questions, total score, duration, tags).",
        annotations(read_only_hint = true)
    )]
    async fn list_exams(
        &self,
        Parameters(args): Parameters<ListExamsArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::get_exams(self.app.clone()).await {
            Ok(list) => {
                let query = args
                    .search
                    .as_deref()
                    .map(|q| q.trim().to_lowercase())
                    .filter(|q| !q.is_empty());
                let data: Vec<Value> = list
                    .iter()
                    .filter(|e| {
                        query.as_ref().is_none_or(|q| {
                            e.title.to_lowercase().contains(q)
                                || e.exam_style
                                    .as_deref()
                                    .is_some_and(|s| s.to_lowercase().contains(q))
                        })
                    })
                    .map(|e| {
                        json!({ "id": e.id, "title": e.title, "origin": e.origin, "examStyle": e.exam_style, "skills": e.skills,
                                "status": e.status, "sections": e.section_count, "questions": e.item_count,
                                "pendingGroups": e.pending_groups, "totalScore": e.total_score,
                                "minutes": e.time_limit_sec.map(|s| s / 60),
                                "tags": e.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>() })
                    })
                    .collect();
                let n = data.len();
                done(json!(data), format!("看了试卷库：{n} 份"), None)
            }
            Err(e) => failed("没能查看试卷库", e),
        }
    }

    #[tool(
        description = "Read one mock exam: its direction, the model's understanding of the referenced exam, duration, the outline (sections → question groups with ids, params, status) and every question with answers (outline_only = true leaves the questions out).",
        annotations(read_only_hint = true)
    )]
    async fn get_exam(
        &self,
        Parameters(args): Parameters<GetExamArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::get_exam(self.app.clone(), args.exam_id).await {
            Ok(exam) => done(
                exam_view(&exam, !args.outline_only),
                format!("看了试卷《{}》", exam.summary.title),
                None,
            ),
            Err(e) => failed("没能查看试卷", e),
        }
    }

    #[tool(
        description = "Creates a draft mock exam from a direction: which exam to model it on (free text), the skills, difficulty, topic and other requirements. It starts with no sections; then build the outline with save_exam_outline (or copy the structure of an existing exam with copy_from_exam_id).",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn create_exam(
        &self,
        Parameters(args): Parameters<CreateExamArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let direction = match args.direction.to_direction() {
            Ok(d) => d,
            Err(message) => return needs_revision(message, "核对要考的技能".to_string()),
        };
        let request = CreateExamRequest {
            title: args.title,
            direction,
            copy_from_exam_id: args.copy_from_exam_id,
        };
        match crate::handlers::create_exam(self.app.clone(), request).await {
            Ok(exam) => done(
                exam_data(&exam),
                format!("新建了试卷《{}》", exam.summary.title),
                Some(exam_card(&exam, None)),
            ),
            Err(e) => failed("没能新建试卷", e),
        }
    }

    #[tool(
        description = "Changes a mock exam's direction (referenced exam, skills, difficulty, topic, requirements).",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn update_exam_direction(
        &self,
        Parameters(args): Parameters<UpdateExamDirectionArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let direction = match args.direction.to_direction() {
            Ok(d) => d,
            Err(message) => return needs_revision(message, "核对要考的技能".to_string()),
        };
        let request = UpdateExamDirectionRequest {
            exam_id: args.exam_id,
            direction,
        };
        match crate::handlers::update_exam_direction(self.app.clone(), request).await {
            Ok(exam) => done(
                exam_data(&exam),
                format!("改了试卷《{}》的出卷方向", exam.summary.title),
                None,
            ),
            Err(e) => failed("没能修改出卷方向", e),
        }
    }

    #[tool(
        description = "Renames a mock exam, changes its description, or sets its duration (one countdown for the whole paper; when time is up the learner can only hand in).",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn rename_exam(
        &self,
        Parameters(args): Parameters<RenameExamArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let request = UpdateExamInfoRequest {
            exam_id: args.exam_id,
            title: args.title,
            description: args.description,
            time_limit_sec: args.time_limit_minutes.map(|m| m.max(0) * 60),
        };
        match crate::handlers::update_exam_info(self.app.clone(), request).await {
            Ok(exam) => done(
                json!({ "id": exam.summary.id, "title": exam.summary.title }),
                format!("试卷改名为《{}》", exam.summary.title),
                None,
            ),
            Err(e) => failed("没能修改试卷名称", e),
        }
    }

    #[tool(
        description = "Replaces a mock exam's whole outline (sections, question groups, scoring). Use the exam's own question types and names (typeName), each mapped to a prototype from exam_prototypes. Problems come back with their position; fix them and submit again.",
        annotations(read_only_hint = false, destructive_hint = true)
    )]
    async fn save_exam_outline(
        &self,
        Parameters(args): Parameters<SaveExamOutlineArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let outline: ExamOutline = match serde_json::from_value(args.outline) {
            Ok(o) => o,
            Err(e) => {
                return needs_revision(
                    format!(
                    "The outline does not match the format: {e}. See exam_prototypes for params."
                ),
                    "核对试卷大纲的格式".to_string(),
                )
            }
        };
        let request = SaveExamOutlineRequest {
            exam_id: args.exam_id,
            outline,
        };
        match crate::handlers::save_exam_outline(self.app.clone(), request).await {
            Ok(exam) => done(
                exam_data(&exam),
                format!(
                    "排好了试卷《{}》的结构：{} 个部分、{} 组题",
                    exam.summary.title, exam.summary.section_count, exam.summary.group_count
                ),
                Some(exam_card(&exam, None)),
            ),
            Err(AppError::ValidationError(problems)) => needs_revision(
                format!("Fix these problems and submit the whole outline again:\n{problems}"),
                "核对试卷结构，重新整理".to_string(),
            ),
            Err(e) => failed("没能保存试卷结构", e),
        }
    }

    #[tool(
        description = "Copies an existing passage question set into a mock exam (a snapshot: later changes to the set do not affect the exam). Its questions are split into groups by type.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn add_exam_question_set(
        &self,
        Parameters(args): Parameters<AddExamQuestionSetArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let request = AddExamQuestionSetRequest {
            exam_id: args.exam_id,
            set_id: args.set_id,
            section_id: args.section_id,
        };
        match crate::handlers::add_exam_question_set(self.app.clone(), request).await {
            Ok(exam) => done(
                exam_data(&exam),
                format!("把一套已有的题放进了试卷《{}》", exam.summary.title),
                None,
            ),
            Err(e) => failed("没能把题组放进试卷", e),
        }
    }

    #[tool(
        description = "Changes one question of a mock exam (content, answer, explanation). It must stay in its group's prototype and keep the group valid.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn update_exam_item(
        &self,
        Parameters(args): Parameters<UpdateExamItemArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let item: ItemDraft = match serde_json::from_value(args.item) {
            Ok(i) => i,
            Err(e) => {
                return needs_revision(
                    format!("The question does not match the format: {e}. See exam_prototypes."),
                    "核对题目的格式".to_string(),
                )
            }
        };
        let request = UpdateExamItemRequest {
            item_id: args.item_id,
            item,
            resolved: args.resolved,
            clear_figure: false,
        };
        match crate::handlers::update_exam_item(self.app.clone(), request).await {
            Ok(exam) => done(
                json!({ "examId": exam.summary.id, "status": exam.summary.status }),
                format!("改了试卷《{}》里的一道题", exam.summary.title),
                None,
            ),
            Err(AppError::ValidationError(problems)) => needs_revision(
                format!("Fix these problems and submit the question again:\n{problems}"),
                "核对题目，重新整理".to_string(),
            ),
            Err(e) => failed("没能修改题目", e),
        }
    }

    #[tool(
        description = "Plans the mock exam in the background from its direction: the model writes its understanding of the referenced exam (sections, question types, counts, timing, scoring, what it is unsure about) and the whole outline, replacing the current structure and its questions. Show the learner the understanding (get_exam) when it finishes; with feedback, the previous plan is revised by it. You get a notice when it is done.",
        annotations(read_only_hint = false, destructive_hint = true)
    )]
    async fn plan_exam(
        &self,
        Parameters(args): Parameters<PlanExamArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let request = crate::types::exam::StartExamPlanningRequest {
            exam_id: args.exam_id,
            feedback: args.feedback,
        };
        match crate::handlers::start_exam_planning(self.app.clone(), request).await {
            Ok(job) => {
                crate::mcp::job_notice::track(&job, true);
                let exam = crate::handlers::get_exam(self.app.clone(), args.exam_id)
                    .await
                    .ok();
                done(
                    json!({ "jobId": job, "note": "Planning runs in the background; you will get a notice when it finishes. Then read get_exam and show the learner the understanding." }),
                    "后台在规划试卷结构".to_string(),
                    exam.as_ref().map(|e| exam_card(e, Some(&job))),
                )
            }
            Err(e) => failed("没能开始规划试卷", e),
        }
    }

    #[tool(
        description = "Writes the questions of a mock exam in the background: first the new reading / listening materials (saved to the passage library), then every question group by its prototype. Run it after the outline is agreed. You get a notice when it is done; groups that failed can be retried by id.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn generate_exam(
        &self,
        Parameters(args): Parameters<GenerateExamArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let request = crate::types::exam::StartExamGenerationRequest {
            exam_id: args.exam_id,
            group_ids: args.group_ids,
        };
        match crate::handlers::start_exam_generation(self.app.clone(), request).await {
            Ok(job) => {
                crate::mcp::job_notice::track(&job, true);
                let exam = crate::handlers::get_exam(self.app.clone(), args.exam_id)
                    .await
                    .ok();
                done(
                    json!({ "jobId": job }),
                    "后台在出题".to_string(),
                    exam.as_ref().map(|e| exam_card(e, Some(&job))),
                )
            }
            Err(e) => failed("没能开始出题", e),
        }
    }

    #[tool(
        description = "Analyses a sample paper the learner attached to this conversation (PDF, scanned images, photos, Word) in the background: its sections, question types, counts, timing and scoring are written into the exam's direction as the sample, which then takes priority over your own knowledge when planning. Only the structure is read; the original questions are not imported.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn analyze_exam_sample(
        &self,
        Parameters(args): Parameters<AnalyzeSampleArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let Some(conversation) = crate::mcp::job_notice::current_conversation() else {
            return failed(
                "没能读样卷",
                AppError::ValidationError("找不到这个对话的附件".to_string()),
            );
        };
        let paths = match crate::handlers::agent_paths(&self.app) {
            Ok(p) => p,
            Err(e) => return failed("没能读样卷", e),
        };
        let mut files = Vec::new();
        for name in &args.files {
            match crate::services::tutor_chat::attachment_path(&paths, &conversation, name) {
                Ok(p) => files.push(p.to_string_lossy().into_owned()),
                Err(e) => return failed("没能读样卷", e),
            }
        }
        let request = crate::types::exam::StartExamAnalysisRequest {
            exam_id: args.exam_id,
            files,
        };
        match crate::handlers::start_exam_analysis(self.app.clone(), request).await {
            Ok(job) => {
                crate::mcp::job_notice::track(&job, true);
                done(
                    json!({ "jobId": job, "note": "When it finishes, plan_exam uses the sample." }),
                    format!("后台在读样卷（{} 个文件）", args.files.len()),
                    None,
                )
            }
            Err(e) => failed("没能读样卷", e),
        }
    }

    #[tool(
        description = "Turns a paper the learner attached to this conversation (scanned pages, photos, PDF, Word) into an electronic mock exam EXACTLY as printed, in the background: sections, instructions, question numbers, questions, options, passages, word banks and pictures are copied, nothing is added or rewritten; answers come from the paper's answer key, or are worked out and marked for checking when the paper has none. Use it when the learner wants the paper itself (录入 / 转成电子版 / 原样). Do not plan or generate questions for it afterwards. You get a notice when it is done; then read get_exam and tell the learner what was recorded, what was left out (sourceNote) and how many questions need checking (toCheck), and open_page (target exam) so they can compare it with the original paper.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn transcribe_exam(
        &self,
        Parameters(args): Parameters<TranscribeExamArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let Some(conversation) = crate::mcp::job_notice::current_conversation() else {
            return failed(
                "没能录入原卷",
                AppError::ValidationError("找不到这个对话的附件".to_string()),
            );
        };
        let paths = match crate::handlers::agent_paths(&self.app) {
            Ok(p) => p,
            Err(e) => return failed("没能录入原卷", e),
        };
        let mut files = Vec::new();
        for name in &args.files {
            match crate::services::tutor_chat::attachment_path(&paths, &conversation, name) {
                Ok(p) => files.push(p.to_string_lossy().into_owned()),
                Err(e) => return failed("没能录入原卷", e),
            }
        }
        let request = crate::types::exam::StartExamTranscriptionRequest {
            files,
            title: args.title,
            note: args.note,
            exam_id: None,
            group_ids: Vec::new(),
            group_note: None,
        };
        match crate::handlers::start_exam_transcription(self.app.clone(), request).await {
            Ok(job) => {
                crate::mcp::job_notice::track(&job, true);
                done(
                    json!({ "jobId": job, "note": "Transcribing runs in the background; you will get a notice when it finishes. Then read get_exam." }),
                    format!("后台在录入原卷（{} 个文件）", args.files.len()),
                    None,
                )
            }
            Err(e) => failed("没能录入原卷", e),
        }
    }

    #[tool(
        description = "Copies some question groups of a transcribed exam again from the original paper, in the background (e.g. a group that failed, or one the learner says is wrong). Put what was wrong in note.",
        annotations(read_only_hint = false, destructive_hint = true)
    )]
    async fn retranscribe_exam_groups(
        &self,
        Parameters(args): Parameters<RetranscribeArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let request = crate::types::exam::StartExamTranscriptionRequest {
            files: Vec::new(),
            title: None,
            note: None,
            exam_id: Some(args.exam_id),
            group_ids: args.group_ids.clone(),
            group_note: args.note,
        };
        match crate::handlers::start_exam_transcription(self.app.clone(), request).await {
            Ok(job) => {
                crate::mcp::job_notice::track(&job, true);
                done(
                    json!({ "jobId": job }),
                    format!("后台在重新录入 {} 组题", args.group_ids.len()),
                    None,
                )
            }
            Err(e) => failed("没能重新录入", e),
        }
    }

    #[tool(
        description = "Marks questions of a transcribed exam as checked, after the learner compared them with the original paper and said they are right: clears their \"to check\" note and records answers that you worked out as confirmed.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn confirm_exam_items(
        &self,
        Parameters(args): Parameters<ConfirmExamItemsArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::resolve_exam_items(self.app.clone(), args.item_ids.clone()).await {
            Ok(exam) => done(
                json!({ "examId": exam.summary.id, "confirmed": args.item_ids.len() }),
                format!(
                    "确认了试卷《{}》里的 {} 道题",
                    exam.summary.title,
                    args.item_ids.len()
                ),
                None,
            ),
            Err(e) => failed("没能确认题目", e),
        }
    }

    #[tool(
        description = "The learner's attempts at a mock exam, oldest first: id, status (in_progress = not handed in yet / submitted = writing and speaking still being graded / graded), plan_id when it was a plan task, total and reference score, section scores. Use it to compare attempts; exam_attempt goes through one.",
        annotations(read_only_hint = true)
    )]
    async fn exam_results(
        &self,
        Parameters(args): Parameters<ExamArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::get_exam_attempts(self.app.clone(), args.exam_id).await {
            Ok(list) => {
                let n = list.len();
                done(
                    serde_json::to_value(&list).unwrap_or_default(),
                    format!("看了这份试卷的 {n} 次成绩"),
                    None,
                )
            }
            Err(e) => failed("没能查看成绩", e),
        }
    }

    #[tool(
        description = "One attempt question by question in paper order: the question, the learner's answer, score / max, the correct answer and explanation, and for writing / speaking the criterion scores, comment, suggestion and transcript; section scores and minutes spent. wrong_only = true gives only the questions that lost points. Use it to go through mistakes with the learner.",
        annotations(read_only_hint = true)
    )]
    async fn exam_attempt(
        &self,
        Parameters(args): Parameters<ExamAttemptArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let attempt =
            match crate::handlers::get_exam_attempt(self.app.clone(), args.attempt_id).await {
                Ok(a) => a,
                Err(e) => return failed("没能查看这次作答", e),
            };
        let exam = match crate::handlers::get_exam(self.app.clone(), attempt.brief.exam_id).await {
            Ok(e) => e,
            Err(e) => return failed("没能查看这次作答的试卷", e),
        };
        done(
            attempt_view(&attempt, &exam, args.wrong_only),
            format!("看了《{}》的一次作答", exam.summary.title),
            None,
        )
    }

    #[tool(
        description = "Grade the writing / speaking answers of a handed-in attempt again in the background (when grading failed or the learner thinks the score is wrong). You get a notice when it is done.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn regrade_exam_attempt(
        &self,
        Parameters(args): Parameters<ExamAttemptIdArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::regrade_exam_attempt(self.app.clone(), args.attempt_id).await {
            Ok(job) => {
                crate::mcp::job_notice::track(&job, true);
                done(json!({ "jobId": job }), "后台在重新评分".to_string(), None)
            }
            Err(e) => failed("没能重新评分", e),
        }
    }

    #[tool(
        description = "Discards an unfinished (not handed in) attempt of a mock exam, so the next start begins a fresh paper. Its answers so far are dropped. The learner is asked to confirm.",
        annotations(read_only_hint = false, destructive_hint = true)
    )]
    async fn discard_exam_attempt(
        &self,
        Parameters(args): Parameters<ExamAttemptIdArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::discard_exam_attempt(self.app.clone(), args.attempt_id).await {
            Ok(()) => done(
                json!({ "discarded": true }),
                "放弃了这次没交卷的模拟考试".to_string(),
                None,
            ),
            Err(e) => failed("没能放弃这次考试", e),
        }
    }

    #[tool(
        description = "Deletes one handed-in attempt (its score report and recordings) of a mock exam. The learner is asked to confirm.",
        annotations(read_only_hint = false, destructive_hint = true)
    )]
    async fn delete_exam_attempt(
        &self,
        Parameters(args): Parameters<ExamAttemptIdArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::delete_exam_attempt(self.app.clone(), args.attempt_id).await {
            Ok(()) => done(
                json!({ "deleted": true }),
                "删除了一次模拟考试的成绩".to_string(),
                None,
            ),
            Err(e) => failed("没能删除这次成绩", e),
        }
    }

    #[tool(
        description = "Schedules a mock exam in a study plan on a date (changes the date if it is already there). The plan completes only after it is taken.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn add_exam_to_plan(
        &self,
        Parameters(args): Parameters<AddExamToPlanArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let request = crate::types::exam::AddExamToPlanRequest {
            plan_id: args.plan_id,
            exam_id: args.exam_id,
            scheduled_date: args.date.clone(),
        };
        match crate::handlers::add_exam_to_plan(self.app.clone(), request).await {
            Ok(tasks) => done(
                serde_json::to_value(&tasks).unwrap_or_default(),
                format!("把模拟考试排进了计划（{}）", args.date),
                None,
            ),
            Err(e) => failed("没能把模拟考试排进计划", e),
        }
    }

    #[tool(
        description = "Removes a mock exam from a study plan (attempts already taken stay as free attempts). The learner is asked to confirm.",
        annotations(read_only_hint = false, destructive_hint = true)
    )]
    async fn remove_exam_from_plan(
        &self,
        Parameters(args): Parameters<RemoveExamFromPlanArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::remove_exam_from_plan(self.app.clone(), args.plan_id, args.exam_id)
            .await
        {
            Ok(tasks) => done(
                serde_json::to_value(&tasks).unwrap_or_default(),
                "从计划里去掉了模拟考试".to_string(),
                None,
            ),
            Err(e) => failed("没能从计划里去掉模拟考试", e),
        }
    }

    #[tool(
        description = "Deletes one question group (with its questions) from a mock exam; a section left empty is removed too. The learner is asked to confirm.",
        annotations(read_only_hint = false, destructive_hint = true)
    )]
    async fn delete_exam_group(
        &self,
        Parameters(args): Parameters<ExamGroupArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::delete_exam_group(self.app.clone(), args.group_id).await {
            Ok(exam) => done(
                exam_data(&exam),
                format!("从试卷《{}》删掉了一组题", exam.summary.title),
                None,
            ),
            Err(e) => failed("没能删除题组", e),
        }
    }

    #[tool(
        description = "Deletes a mock exam with its questions and attempt records (the passages it uses stay in the library). The learner is asked to confirm.",
        annotations(read_only_hint = false, destructive_hint = true)
    )]
    async fn delete_exam(
        &self,
        Parameters(args): Parameters<ExamArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let title = crate::handlers::get_exam(self.app.clone(), args.exam_id)
            .await
            .map(|e| e.summary.title)
            .unwrap_or_default();
        match crate::handlers::delete_exam(self.app.clone(), args.exam_id).await {
            Ok(()) => done(
                json!({ "deleted": true }),
                format!("删除了试卷《{title}》"),
                None,
            ),
            Err(e) => failed("没能删除试卷", e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::exam_attempt::tests::{item_ids, ready_exam};
    use crate::services::exam_attempt::ExamAttemptService;
    use crate::test_support::{memory_pool, test_logger};
    use crate::types::exam::{ItemResponse, ResponseInput, SaveExamResponsesRequest};

    /// 一次作答按试卷顺序逐题给出题目、回答、得分与标准答案；只看错题时去掉拿满分的
    #[tokio::test]
    async fn attempt_view_lists_questions_with_answers_in_paper_order() {
        let pool = memory_pool().await;
        let exam = ready_exam(&pool).await;
        let (a, b, _) = item_ids(&exam);
        let svc = ExamAttemptService::new(pool.clone(), test_logger());
        let attempt = svc.start(exam.summary.id, None).await.unwrap();
        svc.save(&SaveExamResponsesRequest {
            attempt_id: attempt.brief.id,
            responses: vec![
                ResponseInput {
                    item_id: a,
                    response: Some(ItemResponse::Select { chosen: vec![0] }),
                },
                ResponseInput {
                    item_id: b,
                    response: Some(ItemResponse::Select { chosen: vec![0] }),
                },
            ],
            section_elapsed: [(exam.sections[0].id.to_string(), 125_000)]
                .into_iter()
                .collect(),
            listen_plays: Default::default(),
            current_section: None,
        })
        .await
        .unwrap();
        let submitted = svc.submit(attempt.brief.id).await.unwrap();

        let view = attempt_view(&submitted, &exam, false);
        let reading = &view["sections"][0];
        assert_eq!(reading["title"], "Reading");
        assert_eq!(reading["minutes"], 2.0);
        let items = reading["groups"][0]["items"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        // 没有原题号时连续编号；题目内容、回答、标准答案、解析都在
        assert_eq!(items[0]["n"], "1");
        assert_eq!(items[0]["content"]["stem"], "A");
        assert_eq!(items[0]["score"], 2.0);
        assert_eq!(items[1]["n"], "2");
        assert_eq!(items[1]["score"], 0.0);
        assert_eq!(items[1]["answer"]["correct"], json!([1]));
        assert_eq!(items[1]["explanation"], "原文第一句");
        assert!(items[1]["response"].to_string().contains('0'));
        // 写作题号接着阅读往下编
        assert_eq!(view["sections"][1]["groups"][0]["items"][0]["n"], "3");

        // 只看丢分的：阅读只剩第 2 题，写作没评分也算（还没得分）
        let wrong = attempt_view(&submitted, &exam, true);
        let items = wrong["sections"][0]["groups"][0]["items"]
            .as_array()
            .unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["n"], "2");
    }
}
