//! 大纲与小题的结构校验。返回问题清单（为空表示合格），每条带位置，
//! 直接给界面显示、或退回给模型 / AI 老师照着改。只校验结构，不判断内容好坏。
use crate::types::exam::{
    ExamOutline, GroupMaterial, GroupParams, ItemAnswer, ItemContent, ItemDraft, OutlineGroup,
    OutlineSection, Rubric, ScaleAggregate, SectionConversion, Skill, SpeakMode,
};
use std::collections::HashSet;

pub const MAX_SECTIONS: usize = 12;
pub const MAX_GROUPS_PER_SECTION: usize = 20;
pub const MAX_ITEMS_PER_GROUP: u32 = 60;
pub const MAX_POINTS: f64 = 100.0;
const MAX_TYPE_NAME_CHARS: usize = 60;
const MAX_OPTIONS: usize = 8;
const MAX_BANK: usize = 26;
const MAX_FILL_BANK: usize = 40;
const MAX_FILL_WORDS: u32 = 10;
const MAX_SEGMENTS: usize = 12;
const MAX_CRITERIA: usize = 6;
const MAX_TABLE_STEPS: usize = 40;
const MAX_PLAYS: u32 = 5;
/// 朗读题：本机发音评估一次最多 20 秒 / 40 词，留一点余量
const MAX_READ_ALOUD_SEC: u32 = 30;
const MAX_READ_ALOUD_WORDS: usize = 40;

/// 空位标记 `[[n]]` 里的编号，按出现顺序
pub fn blank_markers(text: &str) -> Vec<u32> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("[[") {
        let after = &rest[start + 2..];
        match after.find("]]") {
            Some(end) => {
                if let Ok(n) = after[..end].trim().parse::<u32>() {
                    out.push(n);
                }
                rest = &after[end + 2..];
            }
            None => break,
        }
    }
    out
}

/// 英文词数（按空白分）
pub fn word_count(text: &str) -> usize {
    text.split_whitespace().count()
}

/// 小写、只留字母数字、空白归一（比较原文是否被照抄）
fn plain_words(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// 填空的版式是不是就是材料那篇文章（整篇挖空的完形 / 选词填空），两种情况都算：
/// - 照抄：材料里不少于 6 个词、本身没有空位的句子，有 2 句以上且至少三成原样出现在版式里；
/// - 改写了一遍：版式不短于材料的六成，且材料里四个字母以上的词有一半以上出现在版式里
///   （摘要 / 笔记填空比原文短得多，不会落在这里）。
///
/// 这种题组再显示材料，要么重复一遍文章，要么把空里的答案露出来
pub fn layout_repeats_material(layout: &str, material: &[String]) -> bool {
    let layout_plain = plain_words(&layout.replace("[[", " ").replace("]]", " "));
    let padded = format!(" {layout_plain} ");
    let candidates: Vec<String> = material
        .iter()
        .filter(|s| !s.contains("__") && !s.contains("[["))
        .map(|s| plain_words(s))
        .filter(|s| s.split(' ').count() >= 6)
        .collect();
    let copied = candidates
        .iter()
        .filter(|s| padded.contains(&format!(" {s} ")))
        .count();
    if copied >= 2 && copied * 10 >= candidates.len() * 3 {
        return true;
    }
    let material_plain = plain_words(&material.join(" "));
    let material_len = material_plain.split(' ').filter(|w| !w.is_empty()).count();
    let layout_words: HashSet<&str> = layout_plain.split(' ').collect();
    let layout_len = layout_plain.split(' ').filter(|w| !w.is_empty()).count();
    let content: HashSet<&str> = material_plain
        .split(' ')
        .filter(|w| w.chars().count() >= 4)
        .collect();
    if material_len < 40 || content.is_empty() || layout_len * 10 < material_len * 6 {
        return false;
    }
    let covered = content.iter().filter(|w| layout_words.contains(*w)).count();
    covered * 2 >= content.len()
}

/// 大于 0（NaN 不算）
fn positive(x: f64) -> bool {
    x > 0.0
}

fn blank(s: &str) -> bool {
    s.trim().is_empty()
}

/// 去空白后不重复（忽略大小写）
fn distinct(items: &[String]) -> bool {
    let mut seen = HashSet::new();
    items.iter().all(|s| seen.insert(s.trim().to_lowercase()))
}

fn section_label(i: usize, section: &OutlineSection) -> String {
    format!("第 {} 部分「{}」", i + 1, section.title.trim())
}

fn group_label(section: &str, j: usize, group: &OutlineGroup) -> String {
    format!("{section}第 {} 组「{}」", j + 1, group.type_name.trim())
}

/// 整份大纲：部分、题组、参数、分数换算
pub fn validate_outline(outline: &ExamOutline) -> Vec<String> {
    let mut problems = Vec::new();
    if outline.sections.is_empty() {
        problems.push("试卷至少要有一个部分".to_string());
    }
    if outline.sections.len() > MAX_SECTIONS {
        problems.push(format!("试卷最多 {MAX_SECTIONS} 个部分"));
    }
    for (i, section) in outline.sections.iter().enumerate() {
        let at = section_label(i, section);
        if blank(&section.title) {
            problems.push(format!("{at}：缺少标题"));
        }
        if let Some(t) = section.time_limit_sec {
            if !(60..=4 * 3600).contains(&t) {
                problems.push(format!("{at}：限时要在 1 分钟到 4 小时之间"));
            }
        }
        if let Some(c) = &section.conversion {
            problems.extend(
                conversion_problems(c)
                    .into_iter()
                    .map(|p| format!("{at}：{p}")),
            );
        }
        if section.groups.is_empty() {
            problems.push(format!("{at}：至少要有一组题"));
        }
        if section.groups.len() > MAX_GROUPS_PER_SECTION {
            problems.push(format!("{at}：最多 {MAX_GROUPS_PER_SECTION} 组题"));
        }
        for (j, group) in section.groups.iter().enumerate() {
            let at = group_label(&at, j, group);
            problems.extend(
                group_problems(section.skill, group)
                    .into_iter()
                    .map(|p| format!("{at}：{p}")),
            );
        }
    }
    if let Some(scale) = &outline.scale {
        if blank(&scale.label) {
            problems.push("参考分：缺少名字".to_string());
        }
        match &scale.aggregate {
            ScaleAggregate::Sum => {}
            ScaleAggregate::Average { round_to } => {
                if round_to.is_some_and(|r| !positive(r)) {
                    problems.push("参考分：取整单位要大于 0".to_string());
                }
                if outline.sections.iter().any(|s| s.conversion.is_none()) {
                    problems.push("参考分：取平均时每个部分都要有换算".to_string());
                }
            }
            ScaleAggregate::Linear { max } => {
                if !positive(*max) {
                    problems.push("参考分：满分要大于 0".to_string());
                }
            }
        }
    }
    problems
}

fn conversion_problems(conversion: &SectionConversion) -> Vec<String> {
    let mut problems = Vec::new();
    match conversion {
        SectionConversion::Linear { max } => {
            if !positive(*max) {
                problems.push("换算的满分要大于 0".to_string());
            }
        }
        SectionConversion::Table { steps } => {
            if steps.is_empty() || steps.len() > MAX_TABLE_STEPS {
                problems.push(format!("换算表要有 1–{MAX_TABLE_STEPS} 档"));
                return problems;
            }
            if steps.iter().any(|s| !(0.0..=1.0).contains(&s.min)) {
                problems.push("换算表的得分率要在 0 到 1 之间".to_string());
            }
            if steps.windows(2).any(|w| w[1].min >= w[0].min) {
                problems.push("换算表的得分率要从高到低排列、不能重复".to_string());
            }
            if steps.windows(2).any(|w| w[1].value > w[0].value) {
                problems.push("换算表的分数不能随得分率降低而变高".to_string());
            }
            if steps.last().is_some_and(|s| s.min != 0.0) {
                problems.push("换算表最后一档的得分率要是 0".to_string());
            }
        }
    }
    problems
}

fn rubric_problems(rubric: &Rubric) -> Vec<String> {
    let mut problems = Vec::new();
    if rubric.criteria.is_empty() || rubric.criteria.len() > MAX_CRITERIA {
        problems.push(format!("评分标准要有 1–{MAX_CRITERIA} 个维度"));
    }
    if rubric.criteria.iter().any(|c| blank(&c.name)) {
        problems.push("评分标准的维度缺少名字".to_string());
    }
    let names: Vec<String> = rubric.criteria.iter().map(|c| c.name.clone()).collect();
    if !distinct(&names) {
        problems.push("评分标准的维度重名".to_string());
    }
    if rubric.criteria.iter().any(|c| !positive(c.max)) {
        problems.push("评分标准每个维度的满分要大于 0".to_string());
    }
    problems
}

/// 一个题组本身（不含小题）
fn group_problems(skill: Skill, group: &OutlineGroup) -> Vec<String> {
    let mut problems = Vec::new();
    if blank(&group.type_name) {
        problems.push("缺少题型名称".to_string());
    } else if group.type_name.trim().chars().count() > MAX_TYPE_NAME_CHARS {
        problems.push(format!("题型名称最多 {MAX_TYPE_NAME_CHARS} 个字"));
    }
    if !(1..=MAX_ITEMS_PER_GROUP).contains(&group.count) {
        problems.push(format!("题量要在 1–{MAX_ITEMS_PER_GROUP} 之间"));
    }
    if !positive(group.points) || group.points > MAX_POINTS {
        problems.push(format!("每题分值要大于 0、不超过 {MAX_POINTS}"));
    }

    let prototype = group.params.prototype();
    let speaking = skill == Skill::Speaking;
    if speaking != (prototype == crate::types::exam::Prototype::Speak) {
        problems.push("口头作答只能放在口语部分，口语部分也只能是口头作答".to_string());
    }
    if let Some(n) = group.plays {
        if skill != Skill::Listening {
            problems.push("播放次数只用于听力部分".to_string());
        } else if !(1..=MAX_PLAYS).contains(&n) {
            problems.push(format!("播放次数要在 1–{MAX_PLAYS} 之间"));
        }
    }
    if skill == Skill::Listening && group.material == GroupMaterial::None {
        problems.push("听力题组要有材料（已有的短文 / 片段，或要写的新文章）".to_string());
    }
    if let GroupMaterial::NewPassage { brief, key } = &group.material {
        // 共用一篇新文章的几组只要有一组写了说明（出题前会补齐）
        if blank(brief) && key.as_deref().is_none_or(blank) {
            problems.push("要写的新文章缺少说明".to_string());
        }
    }

    match &group.params {
        GroupParams::Select { options, .. } => {
            if !options.is_empty() {
                if options.len() < 2 || options.len() > MAX_OPTIONS {
                    problems.push(format!("共用选项要有 2–{MAX_OPTIONS} 个"));
                }
                if options.iter().any(|o| blank(o)) || !distinct(options) {
                    problems.push("共用选项不能为空或重复".to_string());
                }
            }
        }
        GroupParams::Match { bank, reuse } => {
            // 选项池跟着文章走：规划时可以先空着，出题时写（小题校验要求有）
            if !bank.is_empty() && (bank.len() < 2 || bank.len() > MAX_BANK) {
                problems.push(format!("选项池要有 2–{MAX_BANK} 个选项"));
            }
            if bank.iter().any(|b| blank(&b.key) || blank(&b.text)) {
                problems.push("选项池的选项缺少编号或内容".to_string());
            }
            let keys: Vec<String> = bank.iter().map(|b| b.key.clone()).collect();
            if !distinct(&keys) {
                problems.push("选项池的编号重复".to_string());
            }
            if !bank.is_empty() && !reuse && (group.count as usize) > bank.len() {
                problems.push("选项不能重复使用时，条目不能比选项多".to_string());
            }
        }
        GroupParams::Fill {
            layout,
            bank,
            max_words,
        } => {
            if let Some(m) = max_words {
                if !(1..=MAX_FILL_WORDS).contains(m) {
                    problems.push(format!("每空字数上限要在 1–{MAX_FILL_WORDS} 之间"));
                }
            }
            if !bank.is_empty() {
                if bank.len() < 2 || bank.len() > MAX_FILL_BANK {
                    problems.push(format!("选词池要有 2–{MAX_FILL_BANK} 个词"));
                }
                if bank.iter().any(|w| blank(w)) || !distinct(bank) {
                    problems.push("选词池不能有空词或重复".to_string());
                }
            }
            if let Some(layout) = layout {
                let mut markers = blank_markers(layout);
                let n = markers.len();
                markers.sort_unstable();
                markers.dedup();
                let expected: Vec<u32> = (1..=group.count).collect();
                if markers.len() != n || markers != expected {
                    problems.push(format!(
                        "版式里的空位要正好是 [[1]] 到 [[{}]]，每个出现一次",
                        group.count
                    ));
                }
            }
        }
        GroupParams::Order { .. } => {}
        GroupParams::Write {
            rubric,
            min_words,
            max_words,
        } => {
            problems.extend(rubric_problems(rubric));
            if let (Some(a), Some(b)) = (min_words, max_words) {
                if a > b {
                    problems.push("最少字数不能多于最多字数".to_string());
                }
            }
            if max_words.is_some_and(|m| m == 0 || m > 3000) {
                problems.push("最多字数要在 1–3000 之间".to_string());
            }
        }
        GroupParams::Speak {
            mode,
            rubric,
            prep_sec,
            speak_sec,
        } => {
            if !(5..=600).contains(speak_sec) {
                problems.push("作答时间要在 5 秒到 10 分钟之间".to_string());
            }
            if *mode == SpeakMode::ReadAloud && *speak_sec > MAX_READ_ALOUD_SEC {
                problems.push(format!("朗读题的作答时间最多 {MAX_READ_ALOUD_SEC} 秒"));
            }
            if prep_sec.is_some_and(|p| p > 600) {
                problems.push("准备时间最多 10 分钟".to_string());
            }
            match rubric {
                Some(r) => problems.extend(rubric_problems(r)),
                None if *mode == SpeakMode::Respond => {
                    problems.push("回答题要有评分标准".to_string());
                }
                None => {}
            }
        }
    }
    problems
}

/// 一组题的小题（出题结果、改题）：数量、原型一致、各原型的内容与答案
pub fn validate_items(group: &OutlineGroup, items: &[ItemDraft]) -> Vec<String> {
    let mut problems = Vec::new();
    if items.len() != group.count as usize {
        problems.push(format!("要 {} 道题，实际 {} 道", group.count, items.len()));
    }
    let prototype = group.params.prototype();
    let mut used_keys: HashSet<String> = HashSet::new();
    let mut used_blanks: HashSet<u32> = HashSet::new();
    let mut prompts: Vec<String> = Vec::new();

    for (k, item) in items.iter().enumerate() {
        let at = format!("第 {} 题", k + 1);
        if item.content.prototype() != prototype || item.answer.prototype() != prototype {
            problems.push(format!("{at}：要按「{}」出题", prototype.label()));
            continue;
        }
        let mut p = |msg: &str| problems.push(format!("{at}：{msg}"));
        match (&group.params, &item.content, &item.answer) {
            (
                GroupParams::Select {
                    options: shared,
                    multi,
                    ..
                },
                ItemContent::Select { stem, options },
                ItemAnswer::Select { correct },
            ) => {
                if blank(stem) {
                    p("缺少题干");
                }
                let count = if shared.is_empty() {
                    if options.len() < 2 || options.len() > MAX_OPTIONS {
                        p(&format!("要有 2–{MAX_OPTIONS} 个选项"));
                    }
                    if options.iter().any(|o| blank(o)) || !distinct(options) {
                        p("选项不能为空或重复");
                    }
                    options.len()
                } else {
                    if !options.is_empty() {
                        p("这组用共用选项，题目不要再带选项");
                    }
                    shared.len()
                };
                let unique: HashSet<&usize> = correct.iter().collect();
                if correct.is_empty() || unique.len() != correct.len() {
                    p("正确答案不能为空或重复");
                } else if correct.iter().any(|&c| c >= count) {
                    p("正确答案不在选项里");
                } else if !multi && correct.len() != 1 {
                    p("单选题只能有一个正确答案");
                }
            }
            (
                GroupParams::Match { bank, reuse },
                ItemContent::Match { prompt },
                ItemAnswer::Match { key },
            ) => {
                if bank.len() < 2 {
                    p("选项池要有至少 2 个选项");
                }
                if blank(prompt) {
                    p("缺少条目文字");
                }
                prompts.push(prompt.clone());
                let key_norm = key.trim().to_lowercase();
                if !bank.iter().any(|b| b.key.trim().to_lowercase() == key_norm) {
                    p("答案不在选项池里");
                } else if !reuse && !used_keys.insert(key_norm) {
                    p("选项不能重复使用，这个答案已经用过");
                }
            }
            (
                GroupParams::Fill {
                    layout,
                    bank,
                    max_words,
                },
                ItemContent::Fill { blank: n, text },
                ItemAnswer::Fill { accepted },
            ) => {
                match (layout, text) {
                    (Some(_), Some(_)) => p("这组有版式，题目不要再带句子"),
                    (Some(_), None) => {
                        if !(1..=group.count).contains(n) {
                            p("空位编号不在版式里");
                        }
                    }
                    (None, Some(t)) => {
                        if blank_markers(t) != vec![*n] {
                            p(&format!("句子里要正好有一个空位 [[{n}]]"));
                        }
                    }
                    (None, None) => p("缺少含空位的句子"),
                }
                if !used_blanks.insert(*n) {
                    p("空位编号重复");
                }
                if accepted.is_empty() || accepted.iter().any(|a| blank(a)) {
                    p("缺少答案");
                }
                if let Some(m) = max_words {
                    if accepted.iter().any(|a| word_count(a) > *m as usize) {
                        p(&format!("答案超过了每空 {m} 个词"));
                    }
                }
                if !bank.is_empty()
                    && !accepted
                        .iter()
                        .all(|a| bank.iter().any(|w| w.trim().eq_ignore_ascii_case(a.trim())))
                {
                    p("答案要在选词池里");
                }
            }
            (
                GroupParams::Order { .. },
                ItemContent::Order { segments },
                ItemAnswer::Order { order },
            ) => {
                if segments.len() < 2 || segments.len() > MAX_SEGMENTS {
                    p(&format!("要有 2–{MAX_SEGMENTS} 个片段"));
                }
                if segments.iter().any(|s| blank(s)) || !distinct(segments) {
                    p("片段不能为空或重复");
                }
                let mut sorted = order.clone();
                sorted.sort_unstable();
                if sorted != (0..segments.len()).collect::<Vec<_>>() {
                    p("正确顺序要包含每个片段正好一次");
                } else if order.iter().enumerate().all(|(i, &o)| i == o) {
                    p("显示的顺序不能已经是正确顺序");
                }
            }
            (
                GroupParams::Write { .. },
                ItemContent::Write { prompt, .. },
                ItemAnswer::Write {},
            ) => {
                if blank(prompt) {
                    p("缺少题目");
                }
            }
            (
                GroupParams::Speak { mode, .. },
                ItemContent::Speak { prompt, text },
                ItemAnswer::Speak {},
            ) => {
                if blank(prompt) {
                    p("缺少题目");
                }
                if *mode == SpeakMode::ReadAloud {
                    match text.as_deref() {
                        Some(t) if !blank(t) => {
                            if word_count(t) > MAX_READ_ALOUD_WORDS {
                                p(&format!("朗读的文字最多 {MAX_READ_ALOUD_WORDS} 个词"));
                            }
                        }
                        _ => p("朗读题缺少要读的文字"),
                    }
                }
            }
            _ => p(&format!("要按「{}」出题", prototype.label())),
        }
    }
    if !distinct(&prompts) {
        problems.push("匹配的条目重复".to_string());
    }
    problems
}
