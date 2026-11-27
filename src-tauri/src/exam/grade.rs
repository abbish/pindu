//! 判分：客观原型（选择 / 匹配 / 填空 / 排序）由代码判；书面 / 口头作答返回 None，
//! 由评分任务按评分标准给各维度分，再经 `rubric_points` 折算成这道题的分。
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
            if !given.is_empty()
                && !too_long
                && accepted.iter().any(|a| normalize_answer(a) == given)
            {
                1.0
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
