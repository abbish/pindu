//! 参考分：按大纲里模型给的换算，把各部分原始分换成参考分。界面叫「参考分」，不当成官方分数。
use super::grade::round2;
use crate::types::exam::{ExamScale, ReportedScore, ScaleAggregate, SectionConversion};

/// 一个部分的原始分
#[derive(Debug, Clone, Copy)]
pub struct SectionRaw<'a> {
    pub raw: f64,
    /// 这一部分的满分（各题分值之和）
    pub full: f64,
    pub conversion: Option<&'a SectionConversion>,
}

fn ratio(raw: f64, full: f64) -> f64 {
    if full > 0.0 {
        (raw / full).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// 一部分换算后的分数；没有换算返回 None
pub fn convert_section(section: &SectionRaw) -> Option<f64> {
    let r = ratio(section.raw, section.full);
    match section.conversion? {
        SectionConversion::Linear { max } => Some(round2(r * max)),
        SectionConversion::Table { steps } => steps
            .iter()
            .find(|s| r + 1e-9 >= s.min)
            .or(steps.last())
            .map(|s| s.value),
    }
}

/// 一部分换算后的满分
fn section_max(section: &SectionRaw) -> f64 {
    match section.conversion {
        Some(SectionConversion::Linear { max }) => *max,
        Some(SectionConversion::Table { steps }) => {
            steps.iter().map(|s| s.value).fold(f64::MIN, f64::max)
        }
        None => section.full,
    }
}

/// 按 `unit` 四舍五入（正好一半时进位），如雅思总分按 0.5
fn round_to(x: f64, unit: f64) -> f64 {
    ((x / unit) + 1e-9).round() * unit
}

/// 整卷参考分
pub fn report(scale: &ExamScale, sections: &[SectionRaw]) -> ReportedScore {
    let converted: Vec<Option<f64>> = sections.iter().map(convert_section).collect();
    let values: Vec<f64> = sections
        .iter()
        .zip(&converted)
        .map(|(s, c)| c.unwrap_or(s.raw))
        .collect();
    let (value, max) = match &scale.aggregate {
        ScaleAggregate::Sum => (
            round2(values.iter().sum()),
            Some(round2(sections.iter().map(section_max).sum())),
        ),
        ScaleAggregate::Average { round_to: unit } => {
            let mean = if values.is_empty() {
                0.0
            } else {
                values.iter().sum::<f64>() / values.len() as f64
            };
            let mean = match unit {
                Some(u) if *u > 0.0 => round_to(mean, *u),
                _ => round2(mean),
            };
            let max = sections.iter().map(section_max).fold(f64::MIN, f64::max);
            (mean, (max > f64::MIN).then_some(max))
        }
        ScaleAggregate::Linear { max } => {
            let raw: f64 = sections.iter().map(|s| s.raw).sum();
            let full: f64 = sections.iter().map(|s| s.full).sum();
            (round2(ratio(raw, full) * max), Some(*max))
        }
    };
    ReportedScore {
        label: scale.label.clone(),
        value,
        max,
        sections: converted,
    }
}
