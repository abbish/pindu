//! 试卷（模拟考试）：看原型说明、建卷、改出卷方向、拼大纲、复制已有题组、改题、删除。
//! 与界面同一组命令（`handlers/exam.rs`）。素材卡片（`redlark.output`）等界面认识试卷后（B3）再给。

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
    /// The learner's own materials to use first: passages / clips (list_passages, get_clips) and word books
    #[serde(default)]
    pub materials: Vec<ExamMaterialArg>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ExamMaterialArg {
    /// passage (a passage or a video clip) / word_book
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
    json!({
        "id": exam.summary.id,
        "title": exam.summary.title,
        "status": exam.summary.status,
        "direction": exam.direction,
        "understanding": exam.understanding,
        "totalScore": exam.summary.total_score,
        "timeLimitSec": exam.summary.time_limit_sec,
        "scale": exam.scale,
        "sections": exam.sections,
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
        description = "List the learner's mock exams (id, title, referenced exam, skills, status draft/ready, sections, questions, total score).",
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
                        json!({ "id": e.id, "title": e.title, "examStyle": e.exam_style, "skills": e.skills,
                                "status": e.status, "sections": e.section_count, "questions": e.item_count,
                                "pendingGroups": e.pending_groups, "totalScore": e.total_score })
                    })
                    .collect();
                let n = data.len();
                done(json!(data), format!("看了试卷库：{n} 份"), None)
            }
            Err(e) => failed("没能查看试卷库", e),
        }
    }

    #[tool(
        description = "Read one mock exam: its direction, the model's understanding of the referenced exam, the outline (sections → question groups with ids, params, status) and every question with answers.",
        annotations(read_only_hint = true)
    )]
    async fn get_exam(
        &self,
        Parameters(args): Parameters<ExamArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::get_exam(self.app.clone(), args.exam_id).await {
            Ok(exam) => done(
                exam_data(&exam),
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
                None,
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
        description = "Renames a mock exam or change its description.",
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
        annotations(read_only_hint = false, destructive_hint = false)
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
                None,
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
