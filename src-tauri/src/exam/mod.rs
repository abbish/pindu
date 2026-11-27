//! 试卷（模拟考试）的规则：作答原型的结构校验、判分、参考分换算、现有题组的映射。
//!
//! 程序只固定作答原型；考试的结构与题型由模型按出卷方向给出（.claude/work/exam-library/plan.md §3）。
//! 类型在 `crate::types::exam`；这里都是纯函数，不碰数据库。
// 判分与参考分在作答（B4）接上之前没有调用方
#[allow(dead_code)]
pub mod grade;
pub mod legacy;
#[allow(dead_code)]
pub mod scale;
pub mod validate;

#[cfg(test)]
mod tests;
