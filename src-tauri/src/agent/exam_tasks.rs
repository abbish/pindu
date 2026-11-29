//! 模拟试卷的 agent 任务：规划结构、写材料、出一组题、写作 / 口语评分、分析样卷。
//! 出卷方向是提示词的组合（plan exam-library §3.2）：参照的考试、技能、难度、主题、要求、素材、样卷、修改意见
//! 都放进用户消息，模型按自己对考试的了解来出；结构化结果经 `submit_exam_*` 交付，Rust 侧（`crate::exam::validate`）再校验。

use super::config::{AgentPaths, AgentTask, TaskWorkspace};
use super::protocol::AgentEvent;
use super::tasks::{run_task_cancellable, run_task_in};
use crate::error::{AppError, AppResult};
use crate::logger::Logger;
use crate::prompts::{self, MessageTemplate, PromptProfile, PromptTask};
use crate::types::ai_model::AIModelConfig;
use crate::types::exam::{ExamDirection, PrototypeInfo};
use serde_json::Value;

pub fn exam_plan_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "exam-plan",
        system_prompt: prompts::system_prompt(PromptTask::ExamPlan, profile, &[]),
        tools: &["submit_exam_plan"],
        // 要回忆考试结构、对照方向取舍
        default_thinking: "medium",
    }
}

pub fn exam_passage_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "exam-passage",
        system_prompt: prompts::system_prompt(PromptTask::ExamPassage, profile, &[]),
        tools: &["submit_exam_passage"],
        default_thinking: "low",
    }
}

pub fn exam_items_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "exam-items",
        system_prompt: prompts::system_prompt(PromptTask::ExamItems, profile, &[]),
        tools: &["submit_exam_items"],
        // 干扰项、答案唯一要想清楚
        default_thinking: "medium",
    }
}

pub fn exam_grade_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "exam-grade",
        system_prompt: prompts::system_prompt(PromptTask::ExamGrade, profile, &[]),
        tools: &["submit_exam_grade"],
        default_thinking: "low",
    }
}

pub fn exam_analyze_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "exam-analyze",
        system_prompt: prompts::system_prompt(PromptTask::ExamAnalyze, profile, &[]),
        tools: &[
            "list_material",
            "read_pdf_text",
            "view_pdf_page",
            "view_image",
            "read_text",
            "submit_exam_sample",
        ],
        default_thinking: "medium",
    }
}

pub fn exam_transcribe_layout_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "exam-transcribe-layout",
        system_prompt: prompts::system_prompt(PromptTask::ExamTranscribeLayout, profile, &[]),
        tools: &[
            // 读原卷用的只读工具（只能看这份试卷的页面目录）
            "list_material",
            "view_image",
            "read_text",
            "submit_exam_layout",
        ],
        // 要看完全部页面、数清题数、判断作答原型
        default_thinking: "medium",
    }
}

pub fn exam_transcribe_group_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "exam-transcribe-group",
        system_prompt: prompts::system_prompt(PromptTask::ExamTranscribeGroup, profile, &[]),
        tools: &[
            // 读原卷用的只读工具（只能看这份试卷的页面目录）
            "list_material",
            "view_image",
            "read_text",
            "submit_exam_group_copy",
        ],
        // 主要是照抄；没有答案页时要自己做题
        default_thinking: "low",
    }
}

/// 照原卷录入的核对：对照原卷逐项核对刚录好的一组，有不对的交回改好的整组
pub fn exam_transcribe_check_task(profile: &PromptProfile) -> AgentTask {
    AgentTask {
        name: "exam-transcribe-check",
        system_prompt: prompts::system_prompt(PromptTask::ExamTranscribeCheck, profile, &[]),
        tools: &[
            "list_material",
            "view_image",
            "read_text",
            "submit_exam_group_check",
        ],
        // 逐字比对、自己做的答案要再验一遍
        default_thinking: "medium",
    }
}

/// 核对一组的消息：这组在原卷的位置 + 抄好的内容（照抄时提交的 JSON）
pub struct GroupCheckSpec<'a> {
    pub pages: &'a str,
    pub section: &'a str,
    pub type_name: &'a str,
    pub labels: &'a str,
    pub group_pages: &'a str,
    pub answer_pages: &'a str,
    pub instructions: &'a str,
    pub copy: &'a str,
    pub prototypes: &'a str,
}

pub fn transcribe_check_message(spec: &GroupCheckSpec) -> String {
    prompts::message(
        MessageTemplate::ExamTranscribeCheck,
        &[
            ("pages", spec.pages),
            ("section", spec.section),
            ("type_name", spec.type_name),
            ("labels", non_empty_or(spec.labels, "原卷没有标")),
            ("group_pages", spec.group_pages),
            ("answer_pages", non_empty_or(spec.answer_pages, "没有")),
            (
                "instructions",
                non_empty_or(spec.instructions, "原卷没有印"),
            ),
            ("copy", spec.copy),
            ("prototypes", spec.prototypes),
        ],
    )
}

/// 在原卷页面目录里跑一个只交一次 `submit_*` 的任务，返回提交的参数
#[allow(clippy::too_many_arguments)]
pub async fn run_submit_in(
    paths: &AgentPaths,
    task: &AgentTask,
    model: &AIModelConfig,
    workspace: &TaskWorkspace,
    message: &str,
    tool: &str,
    logger: &Logger,
    cancelled: impl Fn() -> bool,
    empty: &str,
) -> AppResult<Value> {
    let run = run_task_in(
        paths,
        task,
        model,
        message,
        logger,
        Some(workspace),
        cancelled,
        |_| {},
    )
    .await?;
    let submission = run
        .outcome
        .last_successful_call(tool)
        .ok_or_else(|| AppError::ExternalServiceError(empty.to_string()))?;
    Ok(submission.details.clone())
}

pub fn transcribe_layout_message(pages: &str, note: &str, prototypes: &str) -> String {
    prompts::message(
        MessageTemplate::ExamTranscribeLayout,
        &[("pages", pages), ("note", note), ("prototypes", prototypes)],
    )
}

/// 照抄一组题的消息
pub struct GroupCopySpec<'a> {
    pub pages: &'a str,
    pub section: &'a str,
    pub skill: &'a str,
    pub type_name: &'a str,
    pub prototype: &'a str,
    pub count: u32,
    pub labels: &'a str,
    pub group_pages: &'a str,
    pub answer_pages: &'a str,
    pub instructions: &'a str,
    pub params: &'a str,
    pub material: &'a str,
    pub note: &'a str,
    pub feedback: &'a str,
    pub prototypes: &'a str,
}

pub fn transcribe_group_message(spec: &GroupCopySpec) -> String {
    let count = spec.count.to_string();
    prompts::message(
        MessageTemplate::ExamTranscribeGroup,
        &[
            ("pages", spec.pages),
            ("section", spec.section),
            ("skill", spec.skill),
            ("type_name", spec.type_name),
            ("prototype", spec.prototype),
            ("count", &count),
            ("labels", non_empty_or(spec.labels, "原卷没有标")),
            ("group_pages", spec.group_pages),
            ("answer_pages", non_empty_or(spec.answer_pages, "没有")),
            (
                "instructions",
                non_empty_or(spec.instructions, "原卷没有印"),
            ),
            ("params", spec.params),
            ("material", spec.material),
            ("note", spec.note),
            ("feedback", spec.feedback),
            ("prototypes", spec.prototypes),
        ],
    )
}

/// 模板里变量为空的整行会删掉：要留着这一行时给一个说法
fn non_empty_or<'a>(value: &'a str, fallback: &'a str) -> &'a str {
    if value.trim().is_empty() {
        fallback
    } else {
        value
    }
}

/// 出卷方向写成给模型看的几行
pub fn direction_text(direction: &ExamDirection) -> String {
    let mut lines = Vec::new();
    match &direction.exam_style {
        Some(style) => lines.push(format!("参照的考试：{style}")),
        None => lines.push("参照的考试：没有指定，按学习者的水平和要求设计".to_string()),
    }
    let skills: Vec<&str> = direction.skills.iter().map(|s| s.label()).collect();
    lines.push(format!("要考的技能：{}", skills.join("、")));
    if let Some(d) = &direction.difficulty {
        lines.push(format!("难度：{d}"));
    }
    if let Some(t) = &direction.topic {
        lines.push(format!("主题：{t}"));
    }
    if let Some(r) = &direction.requirements {
        lines.push(format!("其它要求：{r}"));
    }
    lines.join("\n")
}

/// 原型说明（说明 + 参数示例 + 一道题示例），放在消息末尾
pub fn prototypes_text(infos: &[PrototypeInfo]) -> String {
    infos
        .iter()
        .map(|p| {
            format!(
                "- `{}`（{}）：{}\n  params 示例：{}\n  一道题示例：{}",
                p.prototype.as_str(),
                p.label,
                p.description,
                p.params_example,
                p.item_example
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// 跑一个只交一次 `submit_*` 的任务，返回提交的参数
#[allow(clippy::too_many_arguments)]
pub async fn run_submit(
    paths: &AgentPaths,
    task: &AgentTask,
    model: &AIModelConfig,
    message: &str,
    tool: &str,
    logger: &Logger,
    cancelled: impl Fn() -> bool,
    empty: &str,
) -> AppResult<Value> {
    let run = run_task_cancellable(paths, task, model, message, logger, cancelled, |_| {}).await?;
    let submission = run
        .outcome
        .last_successful_call(tool)
        .ok_or_else(|| AppError::ExternalServiceError(empty.to_string()))?;
    Ok(submission.details.clone())
}

/// 规划的消息；`problems` 是上一次提交没通过校验的问题（重交时给，空表示第一次）
pub fn plan_message(
    direction: &ExamDirection,
    materials: &str,
    previous: Option<(&str, &str)>,
    prototypes: &str,
    problems: &str,
) -> String {
    let (previous, feedback) = previous.unwrap_or(("", ""));
    prompts::message(
        MessageTemplate::ExamPlan,
        &[
            ("direction", &direction_text(direction)),
            ("sample", direction.sample.as_deref().unwrap_or("")),
            ("materials", materials),
            ("previous", previous),
            ("feedback", feedback),
            ("problems", problems),
            ("prototypes", prototypes),
        ],
    )
}

pub fn passage_message(
    direction: &ExamDirection,
    section: &str,
    skill: &str,
    brief: &str,
    groups: &str,
) -> String {
    prompts::message(
        MessageTemplate::ExamPassage,
        &[
            ("direction", &direction_text(direction)),
            ("section", section),
            ("skill", skill),
            ("brief", brief),
            ("groups", groups),
        ],
    )
}

/// 出一组题的消息
pub struct ItemsSpec<'a> {
    pub direction: &'a ExamDirection,
    pub section: &'a str,
    pub skill: &'a str,
    pub type_name: &'a str,
    pub prototype: &'a str,
    pub count: u32,
    pub instructions: &'a str,
    pub brief: &'a str,
    pub params: &'a str,
    pub material: &'a str,
    pub feedback: &'a str,
    pub prototypes: &'a str,
}

pub fn items_message(spec: &ItemsSpec) -> String {
    let count = spec.count.to_string();
    prompts::message(
        MessageTemplate::ExamItems,
        &[
            ("direction", &direction_text(spec.direction)),
            ("section", spec.section),
            ("skill", spec.skill),
            ("type_name", spec.type_name),
            ("prototype", spec.prototype),
            ("count", &count),
            ("instructions", spec.instructions),
            ("brief", spec.brief),
            ("params", spec.params),
            ("material", spec.material),
            ("feedback", spec.feedback),
            ("prototypes", spec.prototypes),
        ],
    )
}

/// 评分的消息：`count` 是要评的题数（工具按它核对题号）
pub fn grade_message(exam_style: Option<&str>, count: usize, answers: &str) -> String {
    let count = count.to_string();
    prompts::message(
        MessageTemplate::ExamGrade,
        &[
            ("exam_style", exam_style.unwrap_or("")),
            ("count", &count),
            ("answers", answers),
        ],
    )
}

/// 分析样卷的消息：样卷文件名；模型不能看图时说明只能读文字层
pub fn analyze_message(files: &[String], images: bool) -> String {
    prompts::message(
        MessageTemplate::ExamAnalyze,
        &[
            ("files", &files.join("、")),
            ("images", if images { "1" } else { "" }),
        ],
    )
}

/// 分析样卷：在准备好的工作目录里读文件，返回 `submit_exam_sample` 的参数
#[allow(clippy::too_many_arguments)]
pub async fn analyze_sample(
    paths: &AgentPaths,
    model: &AIModelConfig,
    profile: &PromptProfile,
    workspace: &TaskWorkspace,
    message: &str,
    logger: &Logger,
    cancelled: impl Fn() -> bool,
    on_event: impl FnMut(&AgentEvent),
) -> AppResult<Value> {
    let run = run_task_in(
        paths,
        &exam_analyze_task(profile),
        model,
        message,
        logger,
        Some(workspace),
        cancelled,
        on_event,
    )
    .await?;
    let submission = run
        .outcome
        .last_successful_call("submit_exam_sample")
        .ok_or_else(|| {
            AppError::ExternalServiceError("没有读出这份试卷的结构，请再试一次".to_string())
        })?;
    Ok(submission.details.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::exam::Skill;

    fn direction() -> ExamDirection {
        ExamDirection {
            exam_style: Some("大学英语四级".into()),
            skills: vec![Skill::Reading],
            ..Default::default()
        }
    }

    /// 回归（真实模型试跑发现）：条件块标记写在同一行时整段后文被吞掉，模型收不到材料与原型说明
    #[test]
    fn items_message_keeps_material_brief_and_prototypes() {
        let text = items_message(&ItemsSpec {
            direction: &direction(),
            section: "Reading",
            skill: "阅读",
            type_name: "仔细阅读",
            prototype: "select",
            count: 3,
            instructions: "Choose the best answer.",
            brief: "细节题",
            params: "{}",
            material: "1. Walking is good.\n2. It helps the brain.",
            feedback: "",
            prototypes: "- `select`（选择）",
        });
        for want in [
            "参照的考试：大学英语四级",
            "出题要求：细节题",
            "1. Walking is good.",
            "- `select`（选择）",
        ] {
            assert!(text.contains(want), "缺「{want}」：\n{text}");
        }
        assert!(
            !text.contains("{{") && !text.contains("上次提交的问题"),
            "{text}"
        );
    }

    #[test]
    fn transcribe_messages_keep_pages_and_say_what_is_missing() {
        let layout = transcribe_layout_message("- p001.png：第 1 页", "", "- `select`");
        assert!(layout.contains("- p001.png：第 1 页") && layout.contains("- `select`"));
        assert!(
            !layout.contains("学习者的说明") && !layout.contains("{{"),
            "{layout}"
        );
        let group = transcribe_group_message(&GroupCopySpec {
            pages: "- p001.png：第 1 页",
            section: "Section I",
            skill: "语言知识",
            type_name: "单项选择",
            prototype: "select",
            count: 4,
            labels: "",
            group_pages: "1",
            answer_pages: "",
            instructions: "",
            params: "{\"prototype\":\"select\"}",
            material: "这一组没有单独的文章，不用写 material。",
            note: "答案在最后一页",
            feedback: "",
            prototypes: "- `select`",
        });
        // 空的几项写明「没有」，不让整行消失（模型会以为漏给了）
        for want in [
            "原题号：原卷没有标",
            "答案页：没有",
            "作答说明（原卷）：原卷没有印",
            "题数：4",
            "答案在最后一页",
        ] {
            assert!(group.contains(want), "缺「{want}」：\n{group}");
        }
        assert!(
            !group.contains("上次提交的问题") && !group.contains("{{"),
            "{group}"
        );
    }

    #[test]
    fn grade_message_keeps_answers_with_or_without_exam_style() {
        let with = grade_message(Some("雅思"), 1, "### 第 1 题\n题目：…");
        assert!(
            with.contains("参照的考试：雅思")
                && with.contains("### 第 1 题")
                && with.contains("`expected_count` 写 1"),
            "{with}"
        );
        let without = grade_message(None, 2, "### 第 1 题");
        assert!(
            without.contains("没有参照的考试") && without.contains("### 第 1 题"),
            "{without}"
        );
        assert!(!with.contains("{{") && !without.contains("{{"));
    }

    #[test]
    fn plan_and_passage_messages_keep_every_part() {
        let mut d = direction();
        d.sample = Some("样卷：两部分".into());
        let plan = plan_message(
            &d,
            "- 短文 passageId=3",
            Some(("上一版", "听力少一段")),
            "原型们",
            "第 1 部分：限时要在 1 分钟到 4 小时之间",
        );
        for want in [
            "样卷：两部分",
            "passageId=3",
            "上一版",
            "听力少一段",
            "原型们",
            "上次提交的问题",
            "限时要在 1 分钟到 4 小时之间",
        ] {
            assert!(plan.contains(want), "缺「{want}」：\n{plan}");
        }
        let plain = plan_message(&direction(), "", None, "原型们", "");
        assert!(
            !plain.contains("样卷的结构")
                && !plain.contains("上一版规划")
                && !plain.contains("上次提交的问题")
                && plain.contains("原型们"),
            "{plain}"
        );
        let passage = passage_message(&d, "Reading", "阅读", "380 词科普文", "- 仔细阅读");
        assert!(
            passage.contains("380 词科普文") && passage.contains("- 仔细阅读"),
            "{passage}"
        );
    }

    #[test]
    fn analyze_message_lists_files_and_says_when_images_cannot_be_seen() {
        let files = vec!["a.pdf".to_string(), "b.png".to_string()];
        let seeing = analyze_message(&files, true);
        assert!(
            seeing.contains("样卷文件：a.pdf、b.png") && seeing.contains("分析这份试卷的结构"),
            "{seeing}"
        );
        assert!(
            !seeing.contains("不能看图片") && !seeing.contains("{{"),
            "{seeing}"
        );
        let blind = analyze_message(&files, false);
        assert!(
            blind.contains("不能看图片") && !blind.contains("{{"),
            "{blind}"
        );
    }

    #[test]
    fn transcribe_check_message_keeps_copy_and_says_what_is_missing() {
        let text = transcribe_check_message(&GroupCheckSpec {
            pages: "- p001.png：第 1 页",
            section: "Part A",
            type_name: "单项选择",
            labels: "",
            group_pages: "1",
            answer_pages: "",
            instructions: " ",
            copy: "{\"items\":[]}",
            prototypes: "- `select`",
        });
        for want in [
            "- p001.png：第 1 页",
            "部分：Part A",
            "题型：单项选择",
            "原题号：原卷没有标",
            "答案页：没有",
            "作答说明（原卷）：原卷没有印",
            "{\"items\":[]}",
            "- `select`",
        ] {
            assert!(text.contains(want), "缺「{want}」：\n{text}");
        }
        assert!(!text.contains("{{"), "{text}");
    }
}
