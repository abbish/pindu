//! 判分：客观原型（选择 / 匹配 / 填空 / 排序）由代码判；书面 / 口头作答返回 None，
//! 由评分任务按评分标准给各维度分，再经 `rubric_points` 折算成这道题的分。
//! 填空里的问答题与长答案（`fill_needs_judgment`）：和参考答案一字不差直接满分，对不上也返回 None，交给评分任务按意思判。
use super::validate::word_count;
use crate::types::exam::{GroupParams, ItemAnswer, ItemContent, ItemResponse, Rubric};
use std::collections::HashSet;

/// 分数保留两位小数，避免浮点误差进报告
pub fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// 填空答案的比较形式：去首尾空白、合并空白、弯引号换直引号、去掉结尾标点、忽略大小写
pub fn normalize_answer(text: &str) -> String {
    let unified: String = text
        .chars()
        .map(|c| match c {
            '\u{2018}' | '\u{2019}' => '\'',
            '\u{201C}' | '\u{201D}' => '"',
            _ => c,
        })
        .collect();
    let joined = unified.split_whitespace().collect::<Vec<_>>().join(" ");
    joined
        .trim_end_matches(['.', ',', ';', ':', '!', '?'])
        .trim()
        .to_lowercase()
}

/// 这一空的答案要不要按意思判（对不上参考答案时交给 AI，而不是直接 0 分）：
/// 有词库的（选词填空）、限了 3 个词以内的（考的就是准确的那个词）照参考答案判；
/// 其余的，参考答案有 3 个词以上（一句话、长短语），或者空位紧跟在问句后面（问答题，可以用自己的话答）时按意思判
pub fn fill_needs_judgment(
    params: &GroupParams,
    content: &ItemContent,
    answer: &ItemAnswer,
) -> bool {
    let (
        GroupParams::Fill {
            layout,
            bank,
            max_words,
        },
        ItemContent::Fill { blank, text },
        ItemAnswer::Fill { accepted },
    ) = (params, content, answer)
    else {
        return false;
    };
    if !bank.is_empty() || max_words.is_some_and(|m| m <= 3) || accepted.is_empty() {
        return false;
    }
    let long_answer = accepted.iter().any(|a| word_count(a) >= 3);
    let question = text
        .as_deref()
        .or(layout.as_deref())
        .is_some_and(|t| blank_follows_question(t, *blank));
    long_answer || question
}

/// 空位 `[[n]]` 前面是不是问句：问答题的作答线。跳过空白、作答线（`___`）、冒号、Markdown 加粗、
/// 分值标注（如 `(2 marks)`）和作答引导语（`A:` / `Answer:` / `答：`，可以在下一行）
pub fn blank_follows_question(text: &str, blank: u32) -> bool {
    let marker = format!("[[{blank}]]");
    let Some(i) = text.find(&marker) else {
        return false;
    };
    let noise = |c: char| c.is_whitespace() || matches!(c, '_' | ':' | '：' | '*' | '-');
    let mut before = text[..i].trim_end_matches(noise);
    // 作答引导语
    for lead in ["answer", "ans", "a", "答案", "答"] {
        let lower = before.to_lowercase();
        if lower.ends_with(lead) {
            let head = &before[..before.len() - lead.len()];
            // 是一个单独的词（前面是空白、行首或标点），不是某个词的结尾
            if head.is_empty() || head.ends_with(|c: char| !c.is_alphanumeric()) {
                before = head.trim_end_matches(noise);
                break;
            }
        }
    }
    // 分值标注：问句后面括号里的一小段（不含问号）
    if before.ends_with([')', '）']) {
        if let Some(open) = before.rfind(['(', '（']) {
            let inner = &before[open..];
            if inner.chars().count() <= 20 && !inner.contains(['?', '？']) {
                before = before[..open].trim_end_matches(noise);
            }
        }
    }
    before.ends_with(['?', '？'])
}

/// 一道小题的得分。没作答、作答原型不对得 0；书面 / 口头作答返回 None（要评分任务）
pub fn grade_item(
    params: &GroupParams,
    content: &ItemContent,
    answer: &ItemAnswer,
    response: Option<&ItemResponse>,
    points: f64,
) -> Option<f64> {
    if !params.prototype().is_objective() {
        return None;
    }
    let Some(response) = response else {
        return Some(0.0);
    };
    let fraction = match (params, content, answer, response) {
        (
            GroupParams::Select { multi, partial, .. },
            ItemContent::Select { .. },
            ItemAnswer::Select { correct },
            ItemResponse::Select { chosen },
        ) => {
            let want: HashSet<usize> = correct.iter().copied().collect();
            let got: HashSet<usize> = chosen.iter().copied().collect();
            if want == got {
                1.0
            } else if *multi && *partial && !want.is_empty() {
                let hits = got.intersection(&want).count() as f64;
                let wrong = got.difference(&want).count() as f64;
                ((hits - wrong) / want.len() as f64).max(0.0)
            } else {
                0.0
            }
        }
        (
            GroupParams::Match { .. },
            _,
            ItemAnswer::Match { key },
            ItemResponse::Match { key: given },
        ) => {
            if given.trim().eq_ignore_ascii_case(key.trim()) {
                1.0
            } else {
                0.0
            }
        }
        (
            GroupParams::Fill { max_words, .. },
            _,
            ItemAnswer::Fill { accepted },
            ItemResponse::Fill { text },
        ) => {
            let given = normalize_answer(text);
            let too_long = max_words.is_some_and(|m| word_count(&given) > m as usize);
            if given.is_empty() || too_long {
                0.0
            } else if accepted.iter().any(|a| normalize_answer(a) == given) {
                1.0
            } else if fill_needs_judgment(params, content, answer) {
                // 用自己的话回答的问答题、长答案：交给评分任务按意思判
                return None;
            } else {
                0.0
            }
        }
        (
            GroupParams::Order { partial },
            _,
            ItemAnswer::Order { order },
            ItemResponse::Order { order: given },
        ) => {
            if given == order {
                1.0
            } else if *partial && !order.is_empty() && given.len() == order.len() {
                let right = given.iter().zip(order).filter(|(a, b)| a == b).count();
                right as f64 / order.len() as f64
            } else {
                0.0
            }
        }
        _ => 0.0,
    };
    Some(round2(fraction * points))
}

/// 评分任务给的各维度分 → 这道题的分：每维夹到 0–满分，按总得分率乘这道题的分值。
/// `scores` 与 `rubric.criteria` 一一对应，缺的按 0
pub fn rubric_points(rubric: &Rubric, scores: &[f64], points: f64) -> f64 {
    let full: f64 = rubric.criteria.iter().map(|c| c.max).sum();
    if full <= 0.0 {
        return 0.0;
    }
    let got: f64 = rubric
        .criteria
        .iter()
        .enumerate()
        .map(|(i, c)| scores.get(i).copied().unwrap_or(0.0).clamp(0.0, c.max))
        .sum();
    round2(got / full * points)
}
