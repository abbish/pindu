//! 照原卷录入（D91，plan `.claude/work/exam-transcribe/plan.md` §3.2）：扫描件、照片、PDF 的练习页原样变成电子试卷。
//!
//! 1. 准备：原卷每页存成图片（`exam_source::prepare`）。
//! 2. 第一遍看版面（`submit_exam_layout`）：部分、题组、题数、页码、答案页、没录的部分 → 存成大纲（题组都是 pending），
//!    每组在原卷的位置另存 `layout.json`（重录某一组时用）。
//! 3. 第二遍逐组照抄（`submit_exam_group_copy`）：原题号、题干、选项、答案与来源、插图、文章 / 听力原文 →
//!    Rust 再核对：题数要和第一遍一样（不一样且没说明就交回去重抄一次）、原型参数与小题按 `exam::validate`、
//!    PDF 有文字层时逐句比对原文（对不上的标「待核对」）、听力没有原文的组标失败。每组单独保存、单独失败。
//! 4. 每组录好后再核对一遍（`submit_exam_group_check`）：模型对照原卷逐项看抄好的内容，有不对的交回改好的整组，
//!    改好的也走第 3 步同样的整理与检查，通不过或核对没做完就用原来录的；改了什么写进录入说明。
//!
//! 录入的试卷不能再让 AI 规划或出题（`ExamService::ensure_generated`），只能重录某一组。

use crate::agent::config::TaskWorkspace;
use crate::agent::exam_tasks::{self, GroupCopySpec};
use crate::agent::AgentPaths;
use crate::error::{AppError, AppResult};
use crate::exam::validate::{layout_repeats_material, validate_items, validate_outline};
use crate::logger::Logger;
use crate::repositories::exam_repository::ExamRepository;
use crate::repositories::passage_repository::{NewPassage, PassageRepository};
use crate::services::agent_settings::{AgentSettingsService, AgentTaskKind};
use crate::services::exam::{prototypes, ExamService, TITLE_MAX};
use crate::services::exam_source::{self, SourceManifest};
use crate::services::material_read::{appears_in, tokens};
use crate::services::passage_rules::GeneratedPassage;
use crate::services::prompt_profile::PromptProfileService;
use crate::types::common::Id;
use crate::types::exam::{
    AnswerFrom, ExamDetail, ExamDirection, ExamGroupDetail, ExamOutline, ExamSectionDetail, Figure,
    GroupMaterial, GroupParams, ItemAnswer, ItemContent, ItemDraft, ItemSource, OutlineGroup,
    OutlineSection, SaveExamOutlineRequest, Skill, UpdateExamDirectionRequest,
};
use crate::types::passage::PassageSentence;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// 一组照抄不合格时最多再交回去几次
const GROUP_RETRIES: usize = 1;
/// 学习者的说明最多几个字
pub const NOTE_MAX: usize = 500;
/// 听力题组没录到原文之前，材料先占位（录入的试卷不会再出题，不会去写这篇）
const SCRIPT_PLACEHOLDER: &str = "照原卷录入的听力原文";
/// 和原卷文字层对不上时写进待核对的话
const TEXT_MISMATCH: &str = "和原卷上的文字对不上，请对照原卷核对";

// ---------- 第一遍：版面 ----------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LayoutSubmission {
    title: String,
    sections: Vec<LayoutSection>,
    #[serde(default)]
    answer_pages: Vec<u32>,
    #[serde(default)]
    skipped: Vec<Skipped>,
    #[serde(default)]
    note: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LayoutSection {
    skill: Skill,
    title: String,
    #[serde(default)]
    instructions: Option<String>,
    #[serde(default)]
    time_limit_sec: Option<u32>,
    groups: Vec<LayoutGroup>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LayoutGroup {
    type_name: String,
    #[serde(default)]
    instructions: String,
    params: GroupParams,
    count: u32,
    #[serde(default)]
    points: Option<f64>,
    #[serde(default)]
    pages: Vec<u32>,
    #[serde(default)]
    labels: Option<String>,
    material: String,
    #[serde(default)]
    material_key: Option<String>,
    #[serde(default)]
    script_pages: Vec<u32>,
    #[serde(default)]
    plays: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct Skipped {
    what: String,
    why: String,
}

/// 一组在原卷的位置（`layout.json`，重录某一组时用）
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GroupSourceInfo {
    pub labels: Option<String>,
    pub pages: Vec<u32>,
    /// none / passage / script
    pub material: String,
    pub material_key: Option<String>,
    pub script_pages: Vec<u32>,
}

/// 第一遍的结果里录入时还要用的部分
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LayoutStore {
    pub answer_pages: Vec<u32>,
    /// 录入说明（第一遍写的部分）：整份试卷的说明、没录的部分、默认分值
    pub notes: Vec<String>,
    /// 题组 id → 在原卷的位置
    pub groups: BTreeMap<Id, GroupSourceInfo>,
}

fn layout_path(data_dir: &Path, exam_id: Id) -> PathBuf {
    exam_source::source_dir(data_dir, exam_id).join("layout.json")
}

fn clean(s: &str) -> String {
    s.trim().to_string()
}

/// 说明类文字：模型没有可写的时会写成 "null" / "None" / "无" 这样的占位，当作没有
pub(crate) fn clean_note(s: &str) -> String {
    let t = s.trim();
    if ["null", "none", "n/a", "无", "-", "—"]
        .iter()
        .any(|p| t.eq_ignore_ascii_case(p))
    {
        String::new()
    } else {
        t.to_string()
    }
}

/// 部分说明里放了讲义时写进录入说明的话
const HANDOUT_NOTE: &str = "试卷前面的讲义（词汇表、语法总结等）不是题目，没有录入";

/// 部分的说明是不是讲义而不是作答说明：有表格、有 Markdown 标题，或者有单独一行的加粗标题（「**Part B 语法总结**」）。
/// 讲义（词汇表、语法总结）不属于试卷，不能进说明（D91）。不按长短判断：国内试卷的部分说明本来就可能很长、好几行
pub(crate) fn is_handout(instructions: &str) -> bool {
    let lines: Vec<&str> = instructions
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let table = lines
        .iter()
        .any(|l| l.starts_with('|') && l.matches('|').count() >= 3);
    let heading = lines.iter().any(|l| l.starts_with('#'));
    let bold_title = lines
        .iter()
        .any(|l| l.len() > 4 && l.starts_with("**") && l.ends_with("**"));
    table || heading || bold_title
}

fn pages_label(pages: &[u32]) -> String {
    pages
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join("、")
}

/// 第一遍的提交 → 大纲 + 每组的位置 + 录入说明；不合格返回问题列表
fn outline_from_layout(
    layout: &LayoutSubmission,
    total_pages: u32,
) -> Result<(ExamOutline, Vec<GroupSourceInfo>, Vec<String>), Vec<String>> {
    let mut problems = Vec::new();
    let mut notes = Vec::new();
    let mut infos = Vec::new();
    let mut defaulted_points = false;
    let mut dropped_handout = false;
    let in_range = |p: &u32| (1..=total_pages.max(1)).contains(p);
    let mut sections = Vec::new();
    for (si, s) in layout.sections.iter().enumerate() {
        let mut groups = Vec::new();
        for (gi, g) in s.groups.iter().enumerate() {
            let at = format!(
                "第 {} 部分第 {} 组「{}」",
                si + 1,
                gi + 1,
                g.type_name.trim()
            );
            let pages: Vec<u32> = g.pages.iter().copied().filter(in_range).collect();
            if total_pages > 0 && pages.is_empty() {
                problems.push(format!("{at}：pages 要是原卷的页码（1–{total_pages}）"));
            }
            let points = match g.points {
                Some(p) if p > 0.0 => p,
                _ => {
                    defaulted_points = true;
                    1.0
                }
            };
            let key = g
                .material_key
                .as_deref()
                .map(str::trim)
                .filter(|k| !k.is_empty())
                .map(str::to_string);
            let material = if s.skill == Skill::Listening {
                GroupMaterial::NewPassage {
                    brief: SCRIPT_PLACEHOLDER.to_string(),
                    key: Some(key.clone().unwrap_or_else(|| format!("script-{si}-{gi}"))),
                }
            } else {
                GroupMaterial::None
            };
            let labels = g
                .labels
                .as_deref()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(str::to_string);
            groups.push(OutlineGroup {
                id: None,
                type_name: clean(&g.type_name),
                instructions: clean_note(&g.instructions),
                params: g.params.clone(),
                count: g.count,
                points,
                material,
                brief: Some(format!(
                    "照原卷录入：第 {} 页{}",
                    pages_label(&pages),
                    labels
                        .as_deref()
                        .map(|l| format!("，第 {l} 题"))
                        .unwrap_or_default()
                )),
                plays: if s.skill == Skill::Listening {
                    g.plays
                } else {
                    None
                },
                source_set_id: None,
            });
            infos.push(GroupSourceInfo {
                labels,
                pages,
                material: g.material.trim().to_string(),
                material_key: key,
                script_pages: g.script_pages.iter().copied().filter(in_range).collect(),
            });
        }
        sections.push(OutlineSection {
            id: None,
            skill: s.skill,
            title: clean(&s.title),
            instructions: match s.instructions.as_deref().map(str::trim) {
                Some(i) if is_handout(i) => {
                    dropped_handout = true;
                    None
                }
                // 和某一组的作答说明一样：卷面上那组下面已经有了
                Some(i) if s.groups.iter().any(|g| g.instructions.trim() == i) => None,
                Some(i) if !clean_note(i).is_empty() => Some(i.to_string()),
                _ => None,
            },
            time_limit_sec: s.time_limit_sec.filter(|t| *t > 0),
            conversion: None,
            groups,
        });
    }
    let outline = ExamOutline {
        sections,
        scale: None,
    };
    problems.extend(validate_outline(&outline));
    if !problems.is_empty() {
        return Err(problems);
    }
    if let Some(n) = layout
        .note
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
    {
        notes.push(n.to_string());
    }
    if dropped_handout && !notes.iter().any(|n| n.contains("讲义")) {
        notes.push(HANDOUT_NOTE.to_string());
    }
    for s in &layout.skipped {
        notes.push(format!("没有录入：{}（{}）", s.what.trim(), s.why.trim()));
    }
    if defaulted_points {
        notes.push("原卷没有印分值的题，按每题 1 分算".to_string());
    }
    Ok((outline, infos, notes))
}

// ---------- 第二遍：照抄一组 ----------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GroupCopySubmission {
    #[serde(default)]
    count_note: Option<String>,
    #[serde(default)]
    prototype_note: Option<String>,
    params: GroupParams,
    items: Vec<CopiedItem>,
    #[serde(default)]
    material: Option<CopiedMaterial>,
    #[serde(default)]
    figures: Vec<Figure>,
    #[serde(default)]
    rubric_from: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CopiedItem {
    #[serde(default)]
    label: Option<String>,
    content: ItemContent,
    answer: ItemAnswer,
    #[serde(default)]
    answer_from: Option<String>,
    #[serde(default)]
    explanation: Option<String>,
    #[serde(default)]
    doubt: Option<String>,
    #[serde(default)]
    figure: Option<Figure>,
}

#[derive(Debug, Deserialize)]
struct CopiedMaterial {
    title: String,
    sentences: Vec<CopiedSentence>,
}

#[derive(Debug, Deserialize)]
struct CopiedSentence {
    en: String,
    #[serde(default)]
    paragraph: bool,
}

/// 照抄的一组整理好之后
#[derive(Debug)]
struct CopiedGroup {
    params: GroupParams,
    items: Vec<ItemDraft>,
    figures: Vec<Figure>,
    /// 要存进短文库的文章 / 听力原文
    material: Option<(String, Vec<PassageSentence>)>,
    /// 写进录入说明的话
    notes: Vec<String>,
}

fn figure_ok(f: &Figure, total_pages: u32) -> bool {
    let [x0, y0, x1, y1] = f.rect;
    (1..=total_pages).contains(&f.page)
        && [x0, y0, x1, y1].iter().all(|v| (0.0..=1.0).contains(v))
        && x0 < x1
        && y0 < y1
}

/// 一道题里要和原卷比对的文字
fn item_texts(content: &ItemContent) -> Vec<String> {
    let strip = |t: &str| {
        let mut s = t.to_string();
        for n in crate::exam::validate::blank_markers(t) {
            s = s.replace(&format!("[[{n}]]"), " ");
        }
        s
    };
    match content {
        ItemContent::Select { stem, options } => {
            let mut v = vec![stem.clone()];
            v.extend(options.iter().cloned());
            v
        }
        ItemContent::Match { prompt } => vec![prompt.clone()],
        ItemContent::Fill { text, .. } => text.as_deref().map(strip).into_iter().collect(),
        ItemContent::Order { segments } => segments.clone(),
        ItemContent::Write { prompt, .. } | ItemContent::Speak { prompt, .. } => {
            vec![prompt.clone()]
        }
    }
}

/// 题目文字开头重复的作答说明与原题号去掉（卷面上题号、说明另外显示）：
/// 「Choose the best answer. 1. My belt is …」→「My belt is …」。纯数字题号只认带标点的写法（「1.」「1)」「(1)」），
/// 免得把句子开头的数字当成题号
pub(crate) fn clean_question_text(text: &str, instructions: &str, label: Option<&str>) -> String {
    let mut s = text.trim();
    let ins = instructions.trim();
    if !ins.is_empty() {
        // 说明后面要断开（空白、标点或结束），免得把题干里正好接着的字一起去掉
        if let Some(rest) = s.strip_prefix(ins) {
            if rest.chars().next().is_none_or(|c| !c.is_alphanumeric()) {
                s = rest.trim_start();
            }
        }
    }
    if let Some(l) = label.map(str::trim).filter(|l| !l.is_empty()) {
        // 题号前面还有一段：是作答说明的一部分（模型只抄了半句或多抄了中文）就连同去掉
        if !ins.is_empty() {
            for p in [
                format!(" {l}. "),
                format!(" {l}．"),
                format!(" ({l}) "),
                format!(" （{l}）"),
            ] {
                if let Some(at) = s.find(p.as_str()) {
                    let head = s[..at].trim();
                    if !head.is_empty() && (ins.contains(head) || head.contains(ins)) {
                        s = s[at..].trim_start();
                    }
                    break;
                }
            }
        }
        let mut pats = vec![
            format!("{l}."),
            format!("{l}．"),
            format!("{l})"),
            format!("{l}）"),
            format!("({l})"),
            format!("（{l}）"),
            format!("{l}、"),
        ];
        // 「Q12 题干」这样只用空格隔开的题号：要带数字，单个字母（A / a / I）常常就是题干的第一个词
        if !l.chars().all(|c| c.is_ascii_digit()) && l.chars().any(|c| c.is_ascii_digit()) {
            pats.push(format!("{l} "));
        }
        for p in pats {
            if let Some(rest) = s.strip_prefix(p.as_str()) {
                // 「1.5 metres」：题号后面紧跟数字的是题干里的小数，不是题号
                if rest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                    continue;
                }
                s = rest.trim_start();
                break;
            }
        }
    }
    let s = if s.is_empty() { text.trim() } else { s };
    s.lines()
        .map(|l| answer_line_blank(l).unwrap_or(l))
        .collect::<Vec<_>>()
        .join("\n")
}

/// 去掉 `[[n]]` 空位后剩下的文字
fn splitless_blanks(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("[[") {
        out.push_str(&rest[..start]);
        match rest[start..].find("]]") {
            Some(end) => rest = &rest[start + end + 2..],
            None => {
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// 原卷的作答线「Answer / 答案：____」录成了「Answer / 答案: [[3]]」：只留空位（空位本身就是作答处）
fn answer_line_blank(line: &str) -> Option<&str> {
    let t = line.trim();
    let lower = t.to_lowercase();
    let label_len = ["answer / 答案", "answer/答案", "answer", "答案"]
        .iter()
        .find(|p| lower.starts_with(*p))
        .map(|p| p.len())?;
    let rest = t.get(label_len..)?.trim_start();
    let rest = rest
        .strip_prefix(':')
        .or_else(|| rest.strip_prefix('：'))?
        .trim();
    (rest.starts_with("[[") && rest.ends_with("]]") && rest.matches("[[").count() == 1)
        .then_some(rest)
}

/// 填空版式里，第一个空之前重复的作答说明、词库那几行去掉（界面另外显示说明与词库）；作答线只留空位
pub(crate) fn clean_layout(layout: &str, instructions: &str, bank: &[String]) -> String {
    let bank_words: std::collections::HashSet<String> =
        bank.iter().map(|w| w.trim().to_lowercase()).collect();
    let ins = instructions.trim();
    let mut out = Vec::new();
    let mut seen_blank = false;
    for line in layout.lines() {
        if !seen_blank && line.contains("[[") {
            seen_blank = true;
        }
        if !seen_blank {
            let t = line
                .trim()
                .trim_matches(|c| c == '|' || c == '*' || c == '#')
                .trim();
            let words: Vec<String> = t
                .split(|c: char| c.is_whitespace() || c == ',' || c == '，' || c == '|' || c == '/')
                .filter(|w| !w.is_empty())
                .map(str::to_lowercase)
                .collect();
            let is_bank = !bank_words.is_empty()
                && !words.is_empty()
                && words.iter().all(|w| bank_words.contains(w));
            let is_rule = !t.is_empty()
                && t.chars()
                    .all(|c| c == '-' || c == ':' || c == '|' || c == ' ');
            if (!ins.is_empty() && t == ins) || is_bank || (is_rule && out.is_empty()) {
                continue;
            }
        }
        out.push(answer_line_blank(line).unwrap_or(line));
    }
    let cleaned = out.join("\n").trim().to_string();
    if cleaned.contains("[[") {
        cleaned
    } else {
        layout.to_string()
    }
}

/// 文章标题里带的作答说明去掉（「Part C Reading 阅读（Read and write T or F. 判断正误。）」→「Part C Reading 阅读」）
pub(crate) fn clean_material_title(title: &str, instructions: &str) -> String {
    let t = title.trim();
    let ins = instructions.trim();
    if ins.is_empty() || !t.contains(ins) {
        return t.to_string();
    }
    let cleaned = t
        .replace(&format!("（{ins}）"), "")
        .replace(&format!("({ins})"), "")
        .replace(ins, "");
    let cleaned = cleaned
        .trim()
        .trim_end_matches(['（', '(', '：', ':', '-', '—'])
        .trim()
        .to_string();
    if cleaned.is_empty() {
        t.to_string()
    } else {
        cleaned
    }
}

/// 去掉题干末尾写答案用的横线或括号（「… in a factory. ______」「…(   )」）；句子中间的空不动
fn strip_answer_line(stem: &str) -> String {
    let mut s = stem.trim_end();
    loop {
        let before = s;
        s = s.trim_end_matches(['_', '＿', ' ']);
        for blank in ["(   )", "( )", "()", "（ ）", "（）", "（    ）"] {
            s = s.strip_suffix(blank).unwrap_or(s).trim_end();
        }
        if s == before {
            break;
        }
    }
    if s.is_empty() {
        stem.trim().to_string()
    } else {
        s.to_string()
    }
}

/// 至少几个英文词才比对（单个词、字母选项到处都有，比了也说明不了什么）
const MIN_CHECK_WORDS: usize = 3;

/// 原卷文字层里找不到（按顺序出现）的文字
fn missing_in_source(texts: &[String], source: &[String]) -> Vec<String> {
    texts
        .iter()
        .filter(|t| {
            let words = tokens(t);
            words.len() >= MIN_CHECK_WORDS && !appears_in(&words, source)
        })
        .cloned()
        .collect()
}

/// 第二遍的提交 → 整理、核对；不合格返回给模型看的问题
#[allow(clippy::too_many_arguments)]
/// 核对一组要用到的：这组在原卷的位置与整理时的条件（和照抄时一样）
struct GroupCheck<'a> {
    pages: &'a str,
    section: &'a ExamSectionDetail,
    group: &'a ExamGroupDetail,
    info: &'a GroupSourceInfo,
    answer_pages: &'a str,
    prototypes: &'a str,
    wants_material: bool,
    source_text: Option<&'a [String]>,
    total_pages: u32,
}

/// 核对的提交 → 改好的整组与改了什么；全对（或没交改好的内容）为 None
pub(crate) fn check_fixes(details: Value) -> Option<(Value, Vec<String>)> {
    if details.get("verdict").and_then(Value::as_str) != Some("fixed") {
        return None;
    }
    let copy = details.get("copy").filter(|c| c.is_object())?.clone();
    let fixes: Vec<String> = details
        .get("fixes")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|f| !f.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    Some((copy, fixes))
}

fn copied_group(
    details: Value,
    section: &ExamSectionDetail,
    group: &ExamGroupDetail,
    wants_material: bool,
    source_text: Option<&[String]>,
    total_pages: u32,
    last_attempt: bool,
) -> Result<CopiedGroup, String> {
    let mut sub: GroupCopySubmission =
        serde_json::from_value(details).map_err(|e| format!("提交的格式不对：{e}"))?;
    let type_name = &group.group.type_name;
    let mut notes = Vec::new();
    let count = sub.items.len() as u32;
    if count != group.group.count {
        match sub.count_note.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
            Some(why) => notes.push(format!(
                "「{type_name}」第一遍数的是 {} 题，照抄时按原卷录了 {count} 题：{why}",
                group.group.count
            )),
            None if last_attempt => notes.push(format!(
                "「{type_name}」第一遍数的是 {} 题，照抄时录了 {count} 题，请对照原卷看有没有漏",
                group.group.count
            )),
            None => {
                return Err(format!(
                    "看版面时数到这组有 {} 题，你交了 {count} 题。请对照原卷再数一遍；原卷上这组确实是 {count} 题时，在 countNote 里说明",
                    group.group.count
                ))
            }
        }
    }
    // 第一遍的原型不合适（比如写作题标成了选择）时可以改，但要说明；不说明的交回去，免得为了凑原型编内容
    if sub.params.prototype() != group.group.params.prototype() {
        match sub
            .prototype_note
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
        {
            Some(why) => notes.push(format!(
                "「{type_name}」改按「{}」录入：{why}",
                sub.params.prototype().label()
            )),
            None => {
                return Err(format!(
                    "这组的草稿是「{}」原型，你交的是「{}」。原卷确实应该这样作答时，在 prototypeNote 里说明；否则按草稿的原型照抄",
                    group.group.params.prototype().as_str(),
                    sub.params.prototype().as_str()
                ))
            }
        }
    }
    let mut outline_group = group.group.clone();
    outline_group.params = sub.params.clone();
    outline_group.count = count;
    let mut problems = validate_outline(&ExamOutline {
        sections: vec![OutlineSection {
            id: None,
            skill: section.skill,
            title: section.title.clone(),
            instructions: None,
            time_limit_sec: None,
            conversion: None,
            groups: vec![outline_group.clone()],
        }],
        scale: None,
    });
    let shared_options =
        matches!(&sub.params, GroupParams::Select { options, .. } if !options.is_empty());
    // 卷面上题号、作答说明、词库另外显示，题目文字和版式里重复抄进来的去掉
    let instructions = group.group.instructions.as_str();
    if let GroupParams::Fill {
        layout: Some(layout),
        bank,
        ..
    } = &mut sub.params
    {
        *layout = clean_layout(layout, instructions, bank);
    }
    let mut items: Vec<ItemDraft> = sub
        .items
        .into_iter()
        .map(|it| {
            let label = it
                .label
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty());
            let clean = |t: &str| clean_question_text(t, instructions, label.as_deref());
            let content = match it.content {
                // 判断题题干后面写答案的横线（「______」「(   )」）在电脑上没用
                ItemContent::Select { stem, options } => ItemContent::Select {
                    stem: if shared_options {
                        strip_answer_line(&clean(&stem))
                    } else {
                        clean(&stem)
                    },
                    options,
                },
                ItemContent::Match { prompt } => ItemContent::Match {
                    prompt: clean(&prompt),
                },
                ItemContent::Fill { blank, text } => ItemContent::Fill {
                    blank,
                    text: text.map(|t| clean(&t)),
                },
                other => other,
            };
            // 写作、口语没有标准答案，不记答案来源（界面不要显示「答案是 AI 做的」）
            let answer_from = match &it.answer {
                ItemAnswer::Write {} | ItemAnswer::Speak {} => None,
                _ => Some(match it.answer_from.as_deref() {
                    Some("paper") => AnswerFrom::Paper,
                    _ => AnswerFrom::Ai,
                }),
            };
            ItemDraft {
                source: ItemSource {
                    label,
                    figure: it.figure.filter(|f| figure_ok(f, total_pages)),
                    answer_from,
                    doubt: it
                        .doubt
                        .map(|d| d.trim().to_string())
                        .filter(|d| !d.is_empty()),
                },
                content,
                answer: it.answer,
                explanation: it
                    .explanation
                    .map(|e| e.trim().to_string())
                    .filter(|e| !e.is_empty()),
            }
        })
        .collect();
    problems.extend(validate_items(&outline_group, &items));
    // 每题一句的填空：题目只抄了空位、问题或句子丢了（真实试跑：阅读问答只剩「[[1]]」）。看图写词有插图，不算
    if matches!(&sub.params, GroupParams::Fill { layout: None, .. }) {
        for it in &items {
            if let ItemContent::Fill { text: Some(t), .. } = &it.content {
                let rest: String = splitless_blanks(t);
                if rest.chars().all(|c| !c.is_alphanumeric()) && it.source.figure.is_none() {
                    problems.push(format!(
                        "第 {} 题只有空位：把原卷上的问题或句子照抄进 text，空位 [[n]] 写在作答的地方",
                        it.source.label.as_deref().unwrap_or("?")
                    ));
                }
            }
        }
    }
    if !problems.is_empty() {
        return Err(problems.join("\n"));
    }

    // 有文字层时逐题比对：对不上的标待核对（不退回，扫描件的文字层本来就可能不全）
    if let Some(source) = source_text {
        let shared: Vec<String> = match &sub.params {
            GroupParams::Select { options, .. } => options.clone(),
            GroupParams::Match { bank, .. } => bank.iter().map(|b| b.text.clone()).collect(),
            _ => Vec::new(),
        };
        if !missing_in_source(&shared, source).is_empty() {
            notes.push(format!(
                "「{type_name}」的共用选项有和原卷文字对不上的地方，请核对"
            ));
        }
        for item in &mut items {
            if !missing_in_source(&item_texts(&item.content), source).is_empty() {
                let doubt = match item.source.doubt.take() {
                    Some(d) => format!("{d}；{TEXT_MISMATCH}"),
                    None => TEXT_MISMATCH.to_string(),
                };
                item.source.doubt = Some(doubt);
            }
        }
    }

    // 文章 / 听力原文
    let mut material = None;
    if wants_material {
        if let Some(m) = sub.material {
            let sentences: Vec<PassageSentence> = m
                .sentences
                .into_iter()
                .filter(|s| !s.en.trim().is_empty())
                .map(|s| PassageSentence {
                    en: s.en.trim().to_string(),
                    zh: String::new(),
                    paragraph: s.paragraph,
                    start_ms: None,
                    end_ms: None,
                })
                .collect();
            let english: Vec<String> = sentences.iter().map(|s| s.en.clone()).collect();
            let repeated = matches!(&sub.params, GroupParams::Fill { layout: Some(l), .. }
                if section.skill != Skill::Listening && layout_repeats_material(l, &english));
            if repeated {
                // 整篇挖空：文章就是版式，不再单独存一篇（否则重复显示、露出答案）
            } else if !sentences.is_empty() {
                if let Some(source) = source_text {
                    let off = missing_in_source(&english, source).len();
                    if off > 0 {
                        notes.push(format!(
                            "《{}》有 {off} 句和原卷上的文字对不上，请核对",
                            m.title.trim()
                        ));
                    }
                }
                material = Some((clean_material_title(&m.title, instructions), sentences));
            }
        }
    }
    if matches!(sub.rubric_from.as_deref(), Some("ai"))
        && matches!(
            sub.params,
            GroupParams::Write { .. } | GroupParams::Speak { .. }
        )
    {
        notes.push(format!("「{type_name}」的评分标准原卷上没有，是 AI 补的"));
    }
    Ok(CopiedGroup {
        params: sub.params,
        items,
        figures: sub
            .figures
            .into_iter()
            .filter(|f| figure_ok(f, total_pages))
            .collect(),
        material,
        notes,
    })
}

/// 照原卷录入的文章或听力原文存进短文库（导入的材料，不翻译），返回短文编号
async fn insert_material_passage(
    conn: &mut sqlx::SqliteConnection,
    exam_title: &str,
    section: &ExamSectionDetail,
    title: &str,
    sentences: Vec<PassageSentence>,
) -> AppResult<Id> {
    let word_count = crate::services::passage_rules::english_word_count(&sentences);
    let generated = GeneratedPassage {
        title: title.trim().to_string(),
        sentences,
        target_words: Vec::new(),
        word_count,
        tags: Vec::new(),
    };
    let label = format!("试卷《{exam_title}》");
    PassageRepository::insert_passage_conn(
        conn,
        &NewPassage {
            origin: "imported",
            source_label: Some(&label),
            scene: Some(&format!(
                "照原卷录入的{}材料（{}）",
                section.skill.label(),
                section.title
            )),
            level: "b1",
            sources: &[],
            model_name: None,
            prompt_fingerprint: None,
        },
        &generated,
    )
    .await
}

/// 学习者贴进来的听力原文（已分好句）存成短文，返回短文编号
pub async fn insert_script_passage(
    conn: &mut sqlx::SqliteConnection,
    exam_title: &str,
    section: &ExamSectionDetail,
    group_name: &str,
    sentences: &[String],
) -> AppResult<Id> {
    let sentences = sentences
        .iter()
        .enumerate()
        .map(|(i, en)| PassageSentence {
            en: en.trim().to_string(),
            zh: String::new(),
            paragraph: i == 0,
            start_ms: None,
            end_ms: None,
        })
        .collect();
    insert_material_passage(
        conn,
        exam_title,
        section,
        &format!("{group_name} · 听力原文"),
        sentences,
    )
    .await
}

/// 录入任务的输入
#[derive(Debug, Clone)]
pub struct TranscribeInput {
    pub files: Vec<PathBuf>,
    /// 学习者给的名称；为空用原卷上的
    pub title_given: bool,
    pub note: Option<String>,
}

pub struct ExamTranscriptionService {
    pool: Arc<SqlitePool>,
    logger: Arc<Logger>,
    repo: ExamRepository,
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

fn is_cancel(e: &AppError) -> bool {
    e.to_string().contains(crate::agent::session::CANCELLED)
}

impl ExamTranscriptionService {
    pub fn new(pool: Arc<SqlitePool>, logger: Arc<Logger>) -> Self {
        Self {
            repo: ExamRepository::new(pool.clone()),
            pool,
            logger,
        }
    }

    fn exams(&self) -> ExamService {
        ExamService::new(self.pool.clone(), self.logger.clone())
    }

    /// 新建一份录入的试卷（还没有结构，录入任务里再填）
    pub async fn create(&self, title: Option<&str>) -> AppResult<ExamDetail> {
        let title = title
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(|t| t.chars().take(TITLE_MAX).collect::<String>())
            .unwrap_or_else(|| "录入的试卷".to_string());
        let mut tx = self.repo.begin().await?;
        let id = ExamRepository::insert_exam_conn(
            &mut tx,
            &title,
            None,
            &ExamDirection::default(),
            None,
        )
        .await?;
        ExamRepository::set_transcribed_conn(&mut tx, id, None, 0).await?;
        tx.commit().await?;
        self.logger
            .info("EXAM", &format!("新建了录入的试卷 {id}《{title}》"));
        self.exams().get(id).await
    }

    /// 新建的录入没成（失败或停止）且一组都没录进来时，删掉这份空试卷与原卷文件，不在试卷库里留一份空的
    pub async fn discard_if_empty(&self, exam_id: Id, data_dir: &Path) {
        let Ok(exam) = self.exams().get(exam_id).await else {
            return;
        };
        if !exam.sections.is_empty() {
            return;
        }
        if let Err(e) = self.exams().delete(exam_id).await {
            self.logger
                .warn("EXAM", "没录成的空试卷没删掉", Some(&e.to_string()));
            return;
        }
        let dir = exam_source::source_dir(data_dir, exam_id);
        if let Err(e) = std::fs::remove_dir_all(&dir) {
            if e.kind() != std::io::ErrorKind::NotFound {
                self.logger
                    .warn("EXAM", "没录成的原卷文件没删掉", Some(&e.to_string()));
            }
        }
        self.logger
            .info("EXAM", &format!("录入没成，删掉了空试卷 {exam_id}"));
    }

    fn workspace(&self, data_dir: &Path, exam_id: Id, images: bool) -> TaskWorkspace {
        TaskWorkspace {
            dir: exam_source::pages_dir(data_dir, exam_id),
            skills: Vec::new(),
            env: vec![
                (
                    "REDLARK_MATERIAL_DIR".to_string(),
                    exam_source::pages_dir(data_dir, exam_id)
                        .to_string_lossy()
                        .into_owned(),
                ),
                (
                    "REDLARK_MODEL_IMAGES".to_string(),
                    if images { "1" } else { "0" }.to_string(),
                ),
            ],
        }
    }

    /// 录入整份原卷：准备页面 → 看版面 → 逐组照抄。返回 `{ examId, ready, failed }`
    #[allow(clippy::too_many_arguments)]
    pub async fn transcribe(
        &self,
        exam_id: Id,
        input: &TranscribeInput,
        paths: &AgentPaths,
        data_dir: &Path,
        cancelled: impl Fn() -> bool,
        on_progress: impl Fn(u64, u64, String),
    ) -> AppResult<Value> {
        on_progress(0, 1, "正在准备原卷".to_string());
        let manifest = exam_source::prepare(paths, data_dir, exam_id, &input.files).await?;
        stop_if_cancelled(&cancelled)?;
        let model = AgentSettingsService::new(self.pool.clone(), self.logger.clone())
            .model_for(AgentTaskKind::Exam, None)
            .await?;
        let images = crate::services::material_read::model_sees_images(paths, &model).await;
        let profile = PromptProfileService::load(&self.pool).await?;
        let workspace = self.workspace(data_dir, exam_id, images);
        let total_pages = manifest.pages.len() as u32;
        let note = input.note.clone().unwrap_or_default();
        let prototypes = exam_tasks::prototypes_text(&prototypes());

        // ---- 第一遍：版面 ----
        on_progress(0, 1, "正在看整份原卷".to_string());
        let mut message = exam_tasks::transcribe_layout_message(
            &exam_source::pages_text(&manifest),
            &note,
            &prototypes,
        );
        let mut parsed = None;
        for attempt in 0..=GROUP_RETRIES {
            let details = exam_tasks::run_submit_in(
                paths,
                &exam_tasks::exam_transcribe_layout_task(&profile),
                &model,
                &workspace,
                &message,
                "submit_exam_layout",
                &self.logger,
                &cancelled,
                "没有看出这份原卷的结构，请再试一次",
            )
            .await?;
            stop_if_cancelled(&cancelled)?;
            let layout: LayoutSubmission = serde_json::from_value(details)
                .map_err(|e| AppError::ExternalServiceError(format!("原卷版面的格式不对：{e}")))?;
            match outline_from_layout(&layout, total_pages) {
                Ok(done) => {
                    parsed = Some((layout, done));
                    break;
                }
                Err(problems) => {
                    self.logger.warn(
                        "EXAM",
                        &format!(
                            "试卷 {exam_id} 的原卷版面没通过检查（第 {} 次）",
                            attempt + 1
                        ),
                        Some(&problems.join("；")),
                    );
                    if attempt == GROUP_RETRIES {
                        return Err(AppError::ExternalServiceError(format!(
                            "没有看清原卷的结构：{}",
                            problems.first().cloned().unwrap_or_default()
                        )));
                    }
                    message = format!(
                        "{message}\n\n## 上次提交的问题（对照原卷改好再交）\n\n{}",
                        problems.join("\n")
                    );
                }
            }
        }
        let Some((layout, (outline, infos, notes))) = parsed else {
            return Err(AppError::ExternalServiceError(
                "没有看清原卷的结构，请再试一次".to_string(),
            ));
        };
        let exam = self
            .exams()
            .save_outline(&SaveExamOutlineRequest { exam_id, outline })
            .await?;
        let ids: Vec<Id> = exam
            .sections
            .iter()
            .flat_map(|s| &s.groups)
            .filter_map(|g| g.group.id)
            .collect();
        let store = LayoutStore {
            answer_pages: layout
                .answer_pages
                .iter()
                .copied()
                .filter(|p| (1..=total_pages).contains(p))
                .collect(),
            notes,
            groups: ids.iter().copied().zip(infos).collect(),
        };
        exam_source::write_json(&layout_path(data_dir, exam_id), &store)?;
        let mut tx = self.repo.begin().await?;
        for (id, info) in &store.groups {
            ExamRepository::set_group_source_conn(&mut tx, *id, &info.pages, &[]).await?;
        }
        ExamRepository::set_transcribed_conn(
            &mut tx,
            exam_id,
            Some(&store.notes.join("\n")),
            total_pages,
        )
        .await?;
        tx.commit().await?;
        // 技能跟着原卷；名称没自己起时用原卷上的
        let mut skills: Vec<Skill> = Vec::new();
        for s in &exam.sections {
            if !skills.contains(&s.skill) {
                skills.push(s.skill);
            }
        }
        self.exams()
            .update_direction(&UpdateExamDirectionRequest {
                exam_id,
                direction: ExamDirection {
                    skills,
                    ..Default::default()
                },
            })
            .await?;
        let paper_title: String = layout.title.trim().chars().take(TITLE_MAX).collect();
        if !input.title_given && !paper_title.is_empty() {
            self.repo
                .update_info(exam_id, &paper_title, exam.summary.description.as_deref())
                .await?;
        }
        self.logger.info(
            "EXAM",
            &format!(
                "试卷 {exam_id} 看完了原卷版面：{} 页、{} 组题",
                total_pages,
                ids.len()
            ),
        );

        // ---- 第二遍：逐组照抄 ----
        self.copy_groups(
            exam_id,
            &ids,
            None,
            &manifest,
            &store,
            paths,
            data_dir,
            &workspace,
            &model,
            &profile,
            &note,
            &cancelled,
            &on_progress,
        )
        .await
    }

    /// 重录几组（学习者觉得录得不对时，可以带一句说明）
    #[allow(clippy::too_many_arguments)]
    pub async fn retranscribe(
        &self,
        exam_id: Id,
        group_ids: &[Id],
        group_note: Option<&str>,
        paths: &AgentPaths,
        data_dir: &Path,
        cancelled: impl Fn() -> bool,
        on_progress: impl Fn(u64, u64, String),
    ) -> AppResult<Value> {
        let manifest = exam_source::manifest(data_dir, exam_id)?;
        let store: LayoutStore = exam_source::read_json(&layout_path(data_dir, exam_id))
            .ok_or_else(|| AppError::NotFound("找不到这份试卷录入时的记录".to_string()))?;
        let model = AgentSettingsService::new(self.pool.clone(), self.logger.clone())
            .model_for(AgentTaskKind::Exam, None)
            .await?;
        let images = crate::services::material_read::model_sees_images(paths, &model).await;
        let profile = PromptProfileService::load(&self.pool).await?;
        let workspace = self.workspace(data_dir, exam_id, images);
        self.copy_groups(
            exam_id,
            group_ids,
            group_note,
            &manifest,
            &store,
            paths,
            data_dir,
            &workspace,
            &model,
            &profile,
            "",
            &cancelled,
            &on_progress,
        )
        .await
    }

    /// 逐组照抄并保存；有组失败不影响其它组
    #[allow(clippy::too_many_arguments)]
    async fn copy_groups(
        &self,
        exam_id: Id,
        group_ids: &[Id],
        group_note: Option<&str>,
        manifest: &SourceManifest,
        store: &LayoutStore,
        paths: &AgentPaths,
        data_dir: &Path,
        workspace: &TaskWorkspace,
        model: &crate::types::AIModelConfig,
        profile: &crate::prompts::PromptProfile,
        note: &str,
        cancelled: &impl Fn() -> bool,
        on_progress: &impl Fn(u64, u64, String),
    ) -> AppResult<Value> {
        let total = group_ids.len() as u64;
        let mut ready = 0usize;
        let mut failed = 0usize;
        let mut notes = store.notes.clone();
        for (k, id) in group_ids.iter().enumerate() {
            stop_if_cancelled(cancelled)?;
            // 每组都重新读：前面的组可能刚录好共用的文章
            let exam = self.exams().get(exam_id).await?;
            let Some((section, group)) = exam.sections.iter().find_map(|s| {
                s.groups
                    .iter()
                    .find(|g| g.group.id == Some(*id))
                    .map(|g| (s, g))
            }) else {
                continue;
            };
            on_progress(
                k as u64,
                total,
                format!("正在录：{}", group.group.type_name),
            );
            let info = store.groups.get(id).cloned().unwrap_or_default();
            let on_stage = |stage: String| on_progress(k as u64, total, stage);
            match self
                .copy_group(
                    &exam, section, group, &info, store, manifest, paths, data_dir, workspace,
                    model, profile, note, group_note, cancelled, &on_stage,
                )
                .await
            {
                Ok(group_notes) => {
                    ready += 1;
                    notes.extend(group_notes);
                }
                Err(e) if is_cancel(&e) => return Err(e),
                Err(e) => {
                    failed += 1;
                    let reason = e.user_message();
                    let mut tx = self.repo.begin().await?;
                    ExamRepository::set_group_status_conn(&mut tx, *id, "failed", Some(&reason))
                        .await?;
                    ExamRepository::refresh_status_conn(&mut tx, exam_id).await?;
                    tx.commit().await?;
                }
            }
        }
        // 重录几组时：保留原来的说明，只追加这次的
        let previous = self.exams().get(exam_id).await?.source_note;
        let mut tx = self.repo.begin().await?;
        let mut merged: Vec<String> = previous
            .as_deref()
            .map(|p| p.lines().map(str::to_string).collect())
            .unwrap_or_default();
        for n in notes {
            if !merged.contains(&n) {
                merged.push(n);
            }
        }
        ExamRepository::set_transcribed_conn(
            &mut tx,
            exam_id,
            Some(&merged.join("\n")),
            manifest.pages.len() as u32,
        )
        .await?;
        ExamRepository::refresh_status_conn(&mut tx, exam_id).await?;
        tx.commit().await?;
        on_progress(total, total, "完成".to_string());
        self.logger.info(
            "EXAM",
            &format!("试卷 {exam_id} 照原卷录入结束：{ready} 组录好，{failed} 组失败"),
        );
        if ready == 0 && failed > 0 {
            let reason = self
                .exams()
                .get(exam_id)
                .await?
                .sections
                .iter()
                .flat_map(|s| &s.groups)
                .find_map(|g| g.error.clone())
                .unwrap_or_else(|| "没有录好的题组".to_string());
            return Err(AppError::ExternalServiceError(reason));
        }
        Ok(json!({ "examId": exam_id, "ready": ready, "failed": failed }))
    }

    /// 照抄一组：消息 → 模型 → 整理核对（不合格交回去重抄一次）→ 保存。返回要写进录入说明的话
    #[allow(clippy::too_many_arguments)]
    async fn copy_group(
        &self,
        exam: &ExamDetail,
        section: &ExamSectionDetail,
        group: &ExamGroupDetail,
        info: &GroupSourceInfo,
        store: &LayoutStore,
        manifest: &SourceManifest,
        paths: &AgentPaths,
        data_dir: &Path,
        workspace: &TaskWorkspace,
        model: &crate::types::AIModelConfig,
        profile: &crate::prompts::PromptProfile,
        note: &str,
        group_note: Option<&str>,
        cancelled: &impl Fn() -> bool,
        on_stage: &impl Fn(String),
    ) -> AppResult<Vec<String>> {
        let group_id = group.group.id.unwrap_or_default();
        let exam_id = exam.summary.id;
        // 同一篇文章 / 听力原文：别的组已经录好时直接用
        let shared = info.material_key.as_deref().and_then(|key| {
            exam.sections
                .iter()
                .flat_map(|s| &s.groups)
                .filter(|g| g.group.id != Some(group_id))
                .filter(|g| {
                    g.group
                        .id
                        .and_then(|id| store.groups.get(&id))
                        .and_then(|i| i.material_key.as_deref())
                        == Some(key)
                })
                .find_map(|g| match &g.group.material {
                    GroupMaterial::Passage { passage_id } => Some(*passage_id),
                    _ => None,
                })
        });
        let shared_title = match shared {
            Some(id) => self.repo.passage_summary(id).await?.map(|s| s.0),
            None => None,
        };
        let wants_material = info.material != "none" && shared.is_none();
        let material_text = if let Some(title) = &shared_title {
            format!("和前面的题组共用的文章《{title}》已经录好，不要再写 material。")
        } else if info.material == "script" {
            if info.script_pages.is_empty() {
                "这是听力题。看版面时没有在原卷上找到听力原文（录音稿）；如果你在页面上看到了，就逐句照抄进 material，确实没有就不写 material。".to_string()
            } else {
                format!(
                    "这是听力题，听力原文（录音稿）在第 {} 页，请逐句照抄进 material。",
                    pages_label(&info.script_pages)
                )
            }
        } else if info.material == "passage" {
            "这一组带一篇阅读文章（和题目印在一起），请逐句照抄进 material。如果这组是在文章上直接挖空（完形、选词填空），文章照抄进 params.layout，就不要再写 material。".to_string()
        } else {
            "这一组没有单独的文章，不用写 material。".to_string()
        };
        // 比对用的文字层：这组所在的页
        let mut source_words = Vec::new();
        for p in info.pages.iter().chain(&info.script_pages) {
            if let Some(t) = exam_source::page_text(data_dir, exam_id, *p) {
                source_words.extend(tokens(&t));
            }
        }
        let source_text = (source_words.len() >= 20).then_some(source_words);
        let total_pages = manifest.pages.len() as u32;
        let pages_text = exam_source::pages_text(manifest);
        let prototypes = exam_tasks::prototypes_text(&prototypes());
        let params = serde_json::to_string(&group.group.params).unwrap_or_default();
        let mut feedback = group_note
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(|n| format!("学习者重录这一组时说：{n}"))
            .unwrap_or_default();
        for attempt in 0..=GROUP_RETRIES {
            let message = exam_tasks::transcribe_group_message(&GroupCopySpec {
                pages: &pages_text,
                section: &section.title,
                skill: section.skill.label(),
                type_name: &group.group.type_name,
                prototype: group.group.params.prototype().as_str(),
                count: group.group.count,
                labels: info.labels.as_deref().unwrap_or(""),
                group_pages: &pages_label(&info.pages),
                answer_pages: &pages_label(&store.answer_pages),
                instructions: &group.group.instructions,
                params: &params,
                material: &material_text,
                note,
                feedback: &feedback,
                prototypes: &prototypes,
            });
            let details = exam_tasks::run_submit_in(
                paths,
                &exam_tasks::exam_transcribe_group_task(profile),
                model,
                workspace,
                &message,
                "submit_exam_group_copy",
                &self.logger,
                cancelled,
                "没有录好这组题，请再试一次",
            )
            .await?;
            stop_if_cancelled(cancelled)?;
            let submitted = details.clone();
            match copied_group(
                details,
                section,
                group,
                wants_material,
                source_text.as_deref(),
                total_pages,
                attempt == GROUP_RETRIES,
            ) {
                Ok(copied) => {
                    // 录好以后对照原卷再核对一遍，发现不对的改好（改好的也要通过同样的检查）
                    on_stage(format!("正在核对：{}", group.group.type_name));
                    let check = GroupCheck {
                        pages: &pages_text,
                        section,
                        group,
                        info,
                        answer_pages: &pages_label(&store.answer_pages),
                        prototypes: &prototypes,
                        wants_material,
                        source_text: source_text.as_deref(),
                        total_pages,
                    };
                    let (copied, fixes) = self
                        .check_group(
                            &check, &submitted, copied, paths, workspace, model, profile, cancelled,
                        )
                        .await?;
                    let mut notes = self
                        .save_group(exam, section, group, info, shared, copied)
                        .await?;
                    if !fixes.is_empty() {
                        notes.push(format!(
                            "「{}」核对时改正了：{}",
                            group.group.type_name,
                            fixes.join("；")
                        ));
                    }
                    return Ok(notes);
                }
                Err(problem) => {
                    self.logger.warn(
                        "EXAM",
                        &format!(
                            "题组 {group_id} 照抄的结果没通过检查（第 {} 次）",
                            attempt + 1
                        ),
                        Some(&problem),
                    );
                    if attempt == GROUP_RETRIES {
                        return Err(AppError::ExternalServiceError(format!(
                            "录的题没通过检查：{}",
                            problem.lines().next().unwrap_or("")
                        )));
                    }
                    feedback = problem;
                }
            }
        }
        Err(AppError::ExternalServiceError(
            "没有录好这组题，请再试一次".to_string(),
        ))
    }

    /// 核对录好的一组：模型对照原卷逐项看，全对交 ok，有不对的交改好的整组与改了什么。
    /// 改好的整组走同样的整理与检查（`copied_group`），通不过就用原来录的；核对本身出错（模型没交、超时）
    /// 也用原来录的，不让核对把录好的组弄丢。返回要保存的一组与改了什么
    #[allow(clippy::too_many_arguments)]
    async fn check_group(
        &self,
        check: &GroupCheck<'_>,
        submitted: &Value,
        copied: CopiedGroup,
        paths: &AgentPaths,
        workspace: &TaskWorkspace,
        model: &crate::types::AIModelConfig,
        profile: &crate::prompts::PromptProfile,
        cancelled: &impl Fn() -> bool,
    ) -> AppResult<(CopiedGroup, Vec<String>)> {
        let group = check.group;
        let group_id = group.group.id.unwrap_or_default();
        let copy = serde_json::to_string_pretty(submitted).unwrap_or_default();
        let message = exam_tasks::transcribe_check_message(&exam_tasks::GroupCheckSpec {
            pages: check.pages,
            section: &check.section.title,
            type_name: &group.group.type_name,
            labels: check.info.labels.as_deref().unwrap_or(""),
            group_pages: &pages_label(&check.info.pages),
            answer_pages: check.answer_pages,
            instructions: &group.group.instructions,
            copy: &copy,
            prototypes: check.prototypes,
        });
        let result = exam_tasks::run_submit_in(
            paths,
            &exam_tasks::exam_transcribe_check_task(profile),
            model,
            workspace,
            &message,
            "submit_exam_group_check",
            &self.logger,
            cancelled,
            "没有核对完这组题",
        )
        .await;
        stop_if_cancelled(cancelled)?;
        let details = match result {
            Ok(d) => d,
            Err(e) if is_cancel(&e) => return Err(e),
            Err(e) => {
                self.logger.warn(
                    "EXAM",
                    &format!("题组 {group_id} 核对没做完，用照抄的结果"),
                    Some(&e.user_message()),
                );
                return Ok((copied, Vec::new()));
            }
        };
        let Some((corrected, fixes)) = check_fixes(details) else {
            self.logger
                .info("EXAM", &format!("题组 {group_id} 核对：和原卷一致"));
            return Ok((copied, Vec::new()));
        };
        match copied_group(
            corrected,
            check.section,
            group,
            check.wants_material,
            check.source_text,
            check.total_pages,
            true,
        ) {
            Ok(fixed) => {
                self.logger.info(
                    "EXAM",
                    &format!("题组 {group_id} 核对：改正了 {} 处", fixes.len()),
                );
                Ok((fixed, fixes))
            }
            Err(problem) => {
                self.logger.warn(
                    "EXAM",
                    &format!("题组 {group_id} 核对改好的内容没通过检查，用照抄的结果"),
                    Some(&problem),
                );
                Ok((copied, Vec::new()))
            }
        }
    }

    /// 保存照抄好的一组：参数、小题、插图、文章；听力没有原文时题目照样存下，这组标失败
    async fn save_group(
        &self,
        exam: &ExamDetail,
        section: &ExamSectionDetail,
        group: &ExamGroupDetail,
        info: &GroupSourceInfo,
        shared: Option<Id>,
        copied: CopiedGroup,
    ) -> AppResult<Vec<String>> {
        let exam_id = exam.summary.id;
        let group_id = group.group.id.unwrap_or_default();
        let mut tx = self.pool.begin().await?;
        let passage_id = match (shared, copied.material) {
            (Some(id), _) => Some(id),
            (None, Some((title, sentences))) => Some(
                insert_material_passage(
                    &mut tx,
                    &exam.summary.title,
                    section,
                    if title.is_empty() {
                        &group.group.type_name
                    } else {
                        &title
                    },
                    sentences,
                )
                .await?,
            ),
            (None, None) => None,
        };
        if let Some(passage_id) = passage_id {
            let material = GroupMaterial::Passage { passage_id };
            ExamRepository::set_group_material_conn(&mut tx, group_id, &material).await?;
        } else if section.skill != Skill::Listening && info.material == "passage" {
            // 整篇挖空：文章在版式里，不单独显示
            ExamRepository::set_group_material_conn(&mut tx, group_id, &GroupMaterial::None)
                .await?;
        }
        if copied.items.len() as u32 != group.group.count {
            ExamRepository::set_group_count_conn(&mut tx, group_id, copied.items.len() as u32)
                .await?;
        }
        ExamRepository::set_group_generated_conn(&mut tx, group_id, &copied.params).await?;
        ExamRepository::replace_items_conn(&mut tx, group_id, &copied.items).await?;
        ExamRepository::set_group_source_conn(&mut tx, group_id, &info.pages, &copied.figures)
            .await?;
        let no_script = section.skill == Skill::Listening && passage_id.is_none();
        if no_script {
            ExamRepository::set_group_status_conn(
                &mut tx,
                group_id,
                "failed",
                Some(
                    "原卷上没有找到这段听力的原文（录音稿），题目已经录好；补上原文后才能考这一组",
                ),
            )
            .await?;
        }
        ExamRepository::refresh_status_conn(&mut tx, exam_id).await?;
        tx.commit().await?;
        let mut notes = copied.notes;
        if no_script {
            notes.push(format!(
                "「{}」原卷上没有听力原文，补上原文后才能考",
                group.group.type_name
            ));
        }
        self.logger.info(
            "EXAM",
            &format!(
                "题组 {group_id} 照原卷录好了 {} 题{}",
                copied.items.len(),
                if no_script {
                    "（缺听力原文）"
                } else {
                    ""
                }
            ),
        );
        Ok(notes)
    }
}

#[cfg(test)]
mod real_tests;
#[cfg(test)]
mod tests;
