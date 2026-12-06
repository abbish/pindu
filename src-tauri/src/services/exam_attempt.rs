//! 模拟考试：拿试卷（不含答案）、开始 / 接着考、逐题保存、交卷判分、成绩与对比（plan exam-library B4）。
//! 客观题交卷时代码判分；书面 / 口头作答由评分任务打分（`services/exam_grading.rs`），评完调 `recompute` 出成绩。

use crate::error::{AppError, AppResult};
use crate::exam::grade::{grade_item, round2};
use crate::exam::scale::{convert_section, report, SectionRaw};
use crate::logger::Logger;
use crate::repositories::exam_attempt_repository::{AttemptRow, ExamAttemptRepository};
use crate::services::exam::ExamService;
use crate::types::common::Id;
use crate::types::exam::{
    ExamAnswerView, ExamAttempt, ExamAttemptBrief, ExamDetail, ExamPaper, ExamResponseView,
    GroupMaterial, ItemContent, ItemResponse, PaperGroup, PaperItem, PaperPassage, PaperSection,
    SaveExamResponsesRequest, SectionScore, Skill,
};
use sqlx::SqlitePool;
use std::collections::HashMap;
use std::sync::Arc;

/// 一部分已用时间的上限（防止前端算错写进离谱的值）：24 小时
const MAX_ELAPSED_MS: i64 = 24 * 3600 * 1000;

/// 不限播放次数的听力材料，存下的遍数上限（防止前端算错写进离谱的值）
const MAX_UNLIMITED_PLAYS: u32 = 999;

/// 这份卷子的听力材料（听力部分里以短文为材料的题组）→ 最多播几遍；None 不限。
/// 同一篇材料被几组共用时取各组上限里最大的（作答页同一篇只显示一个播放条，取的是其中设了上限的一组）
pub fn listen_caps(exam: &ExamDetail) -> HashMap<Id, Option<u32>> {
    let mut caps: HashMap<Id, Option<u32>> = HashMap::new();
    for s in exam.sections.iter().filter(|s| s.skill == Skill::Listening) {
        for g in &s.groups {
            let GroupMaterial::Passage { passage_id } = &g.group.material else {
                continue;
            };
            let cap = caps.entry(*passage_id).or_insert(None);
            if let Some(p) = g.group.plays {
                *cap = Some(cap.map_or(p, |c| c.max(p)));
            }
        }
    }
    caps
}

/// 合并前端报来的听力已播遍数：只收这份卷子的听力材料，遍数只增不减、不超过上限。
/// 返回合并后的结果与不属于这份卷子、没有收下的编号
pub fn merge_listen_plays(
    stored: &HashMap<Id, u32>,
    incoming: &HashMap<Id, u32>,
    caps: &HashMap<Id, Option<u32>>,
) -> (HashMap<Id, u32>, Vec<Id>) {
    let mut merged = stored.clone();
    let mut rejected = Vec::new();
    for (id, plays) in incoming {
        let Some(cap) = caps.get(id) else {
            rejected.push(*id);
            continue;
        };
        let value = (*plays).min(cap.unwrap_or(MAX_UNLIMITED_PLAYS));
        let entry = merged.entry(*id).or_insert(0);
        *entry = (*entry).max(value);
    }
    rejected.sort_unstable();
    (merged, rejected)
}

/// 各部分成绩：原始分、满分、换算；没作答 / 没评分的题按 0
pub fn section_scores(exam: &ExamDetail, scores: &HashMap<Id, f64>) -> Vec<SectionScore> {
    exam.sections
        .iter()
        .map(|s| {
            let mut raw = 0.0;
            let mut full = 0.0;
            for g in &s.groups {
                for item in &g.items {
                    full += g.group.points;
                    raw += scores.get(&item.id).copied().unwrap_or(0.0);
                }
            }
            let converted = convert_section(&SectionRaw {
                raw,
                full,
                conversion: s.conversion.as_ref(),
            });
            SectionScore {
                section_id: s.id,
                title: s.title.clone(),
                skill: s.skill,
                raw: round2(raw),
                full: round2(full),
                converted,
            }
        })
        .collect()
}

pub struct ExamAttemptService {
    pool: Arc<SqlitePool>,
    logger: Arc<Logger>,
    repo: ExamAttemptRepository,
}

impl ExamAttemptService {
    pub fn new(pool: Arc<SqlitePool>, logger: Arc<Logger>) -> Self {
        let repo = ExamAttemptRepository::new(pool.clone());
        Self { pool, logger, repo }
    }

    fn exams(&self) -> ExamService {
        ExamService::new(self.pool.clone(), self.logger.clone())
    }

    async fn attempt_row(&self, attempt_id: Id) -> AppResult<AttemptRow> {
        self.repo
            .find(attempt_id)
            .await?
            .ok_or_else(|| AppError::NotFound("这次作答不存在，可能已被删除".to_string()))
    }

    /// 作答页的试卷（不含答案）；还有题组没出好题时不能考
    pub async fn paper(&self, exam_id: Id) -> AppResult<ExamPaper> {
        let exam = self.exams().get(exam_id).await?;
        if exam.summary.status != "ready" {
            return Err(AppError::ValidationError(
                "这份试卷还有题组没出好题，出完才能考".to_string(),
            ));
        }
        let mut passages: HashMap<Id, Option<PaperPassage>> = HashMap::new();
        let mut sections = Vec::with_capacity(exam.sections.len());
        for s in &exam.sections {
            let mut groups = Vec::with_capacity(s.groups.len());
            let mut score = 0.0;
            for g in &s.groups {
                let passage = match &g.group.material {
                    GroupMaterial::Passage { passage_id } => {
                        if !passages.contains_key(passage_id) {
                            let brief = self.repo.passage_brief(*passage_id).await?;
                            passages.insert(
                                *passage_id,
                                brief.map(|b| PaperPassage {
                                    id: *passage_id,
                                    title: b.title,
                                    sentences: b.sentences,
                                    is_clip: b.is_clip,
                                }),
                            );
                        }
                        passages.get(passage_id).cloned().flatten()
                    }
                    _ => None,
                };
                score += g.group.points * g.items.len() as f64;
                groups.push(PaperGroup {
                    id: g.group.id.unwrap_or_default(),
                    type_name: g.group.type_name.clone(),
                    instructions: g.group.instructions.clone(),
                    params: g.group.params.clone(),
                    points: g.group.points,
                    plays: g.group.plays,
                    passage,
                    figures: g.figures.clone(),
                    items: g
                        .items
                        .iter()
                        .map(|i| PaperItem {
                            id: i.id,
                            content: hide_reference(&i.content),
                            label: i.source.label.clone(),
                            figure: i.source.figure.clone(),
                        })
                        .collect(),
                });
            }
            sections.push(PaperSection {
                id: s.id,
                skill: s.skill,
                title: s.title.clone(),
                instructions: s.instructions.clone(),
                time_limit_sec: s.time_limit_sec,
                score: round2(score),
                groups,
            });
        }
        Ok(ExamPaper {
            exam_id,
            title: exam.summary.title.clone(),
            exam_style: exam.direction.exam_style.clone(),
            total_score: exam.summary.total_score,
            time_limit_sec: exam.summary.time_limit_sec,
            sections,
        })
    }

    /// 开始考试：这份试卷（同一个计划，或都是自由作答）有没交卷的就接着用
    pub async fn start(&self, exam_id: Id, plan_id: Option<Id>) -> AppResult<ExamAttempt> {
        self.paper(exam_id).await?;
        if let Some(plan_id) = plan_id {
            crate::services::plan_exams::PlanExamService::new(
                self.pool.clone(),
                self.logger.clone(),
            )
            .check_start(plan_id, exam_id)
            .await?;
        }
        let id = match self.repo.find_open(exam_id, plan_id).await? {
            Some(id) => id,
            None => {
                let id = self.repo.insert(exam_id, plan_id).await?;
                self.logger.info(
                    "EXAM",
                    &format!(
                        "开始模拟考试：试卷 {exam_id}，作答 {id}{}",
                        plan_id.map(|p| format!("（计划 {p}）")).unwrap_or_default()
                    ),
                );
                id
            }
        };
        self.get(id).await
    }

    /// 保存作答与各部分用时；只能改没交卷的
    pub async fn save(&self, request: &SaveExamResponsesRequest) -> AppResult<()> {
        let attempt = self.attempt_row(request.attempt_id).await?;
        if attempt.status != "in_progress" {
            return Err(AppError::ValidationError(
                "这次已经交卷，不能再改答案".to_string(),
            ));
        }
        let exam = self.exams().get(attempt.exam_id).await?;
        let items: HashMap<Id, crate::types::exam::Prototype> = exam
            .sections
            .iter()
            .flat_map(|s| &s.groups)
            .flat_map(|g| {
                g.items
                    .iter()
                    .map(move |i| (i.id, g.group.params.prototype()))
            })
            .collect();
        let section_ids: Vec<String> = exam.sections.iter().map(|s| s.id.to_string()).collect();
        let mut tx = self.repo.begin().await?;
        let mut skipped: Vec<Id> = Vec::new();
        for r in &request.responses {
            // 题目在考试中途被换掉（重新出题 / 重录）：这道的作答存不了，跳过它，其余照存；
            // 整批报错的话界面会一直重试，之后的作答全都存不上
            let Some(prototype) = items.get(&r.item_id) else {
                skipped.push(r.item_id);
                continue;
            };
            match &r.response {
                Some(response) => {
                    if response.prototype() != *prototype {
                        return Err(AppError::ValidationError(format!(
                            "这道题要按「{}」作答",
                            prototype.label()
                        )));
                    }
                    ExamAttemptRepository::upsert_response_conn(
                        &mut tx, attempt.id, r.item_id, response,
                    )
                    .await?;
                }
                None => {
                    ExamAttemptRepository::delete_response_conn(&mut tx, attempt.id, r.item_id)
                        .await?
                }
            }
        }
        let mut elapsed = attempt.section_elapsed.clone();
        for (k, v) in &request.section_elapsed {
            if section_ids.contains(k) {
                elapsed.insert(k.clone(), (*v).clamp(0, MAX_ELAPSED_MS));
            }
        }
        let current = request
            .current_section
            .filter(|id| section_ids.contains(&id.to_string()))
            .or(attempt.current_section);
        let (plays, rejected_plays) = merge_listen_plays(
            &attempt.listen_plays,
            &request.listen_plays,
            &listen_caps(&exam),
        );
        ExamAttemptRepository::update_progress_conn(&mut tx, attempt.id, &elapsed, &plays, current)
            .await?;
        tx.commit().await?;
        if !rejected_plays.is_empty() {
            self.logger.warn(
                "EXAM",
                &format!(
                    "作答 {} 报来的听力播放遍数里有 {} 篇材料不在这份卷子的听力部分，没有保存",
                    attempt.id,
                    rejected_plays.len()
                ),
                Some(&format!("passage_ids: {rejected_plays:?}")),
            );
        }
        if !skipped.is_empty() {
            self.logger.warn(
                "EXAM",
                &format!(
                    "作答 {} 有 {} 道题已不在试卷里（可能改过题），这几道的作答没有保存",
                    attempt.id,
                    skipped.len()
                ),
                Some(&format!("item_ids: {skipped:?}")),
            );
        }
        Ok(())
    }

    /// 交卷：客观题当场判分；有书面 / 口头作答时成绩等评分任务（返回值里 status 为 submitted）
    #[cfg(test)]
    pub async fn submit(&self, attempt_id: Id) -> AppResult<ExamAttempt> {
        Ok(self.submit_once(attempt_id).await?.0)
    }

    /// 交卷；第二个值是不是这一次交上的。已经交过卷（含两次交卷同时到达时后到的那次）
    /// 不再判分，直接返回现在的结果，调用方据此决定要不要开评分任务
    pub async fn submit_once(&self, attempt_id: Id) -> AppResult<(ExamAttempt, bool)> {
        let attempt = self.attempt_row(attempt_id).await?;
        if attempt.status != "in_progress" {
            return Ok((self.get(attempt_id).await?, false));
        }
        let exam = self.exams().get(attempt.exam_id).await?;
        let mut tx = self.repo.begin().await?;
        // 先在事务里把状态改成已交卷（同时只有一个能改到），再读作答判分：判分用的就是交卷那一刻的作答
        if !ExamAttemptRepository::mark_submitted_conn(&mut tx, attempt_id).await? {
            tx.rollback().await?;
            self.logger.info(
                "EXAM",
                &format!("作答 {attempt_id} 已经交过卷，不再重复判分"),
            );
            return Ok((self.get(attempt_id).await?, false));
        }
        let responses: HashMap<Id, ItemResponse> =
            ExamAttemptRepository::responses_conn(&mut tx, attempt_id)
                .await?
                .into_iter()
                .map(|r| (r.item_id, r.response))
                .collect();
        let mut subjective = 0usize;
        for g in exam.sections.iter().flat_map(|s| &s.groups) {
            for item in &g.items {
                let response = responses.get(&item.id);
                let score = grade_item(
                    &g.group.params,
                    &item.content,
                    &item.answer,
                    response,
                    g.group.points,
                );
                if score.is_none() && response.is_some() {
                    subjective += 1;
                }
                if response.is_some() {
                    // 主观题先记 None，评分任务补上（没作答的题没有这一行，按 0 分算）
                    ExamAttemptRepository::set_score_conn(
                        &mut tx,
                        attempt_id,
                        item.id,
                        score,
                        g.group.points,
                        None,
                    )
                    .await?;
                }
            }
        }
        tx.commit().await?;
        self.logger.info(
            "EXAM",
            &format!(
                "交卷：作答 {attempt_id}，{} 道题作答，{subjective} 道等评分",
                responses.len()
            ),
        );
        self.recompute(attempt_id, subjective == 0, None).await?;
        Ok((self.get(attempt_id).await?, true))
    }

    /// 重新评分前：要已经交卷
    pub async fn ensure_submitted(&self, attempt_id: Id) -> AppResult<()> {
        if self.attempt_row(attempt_id).await?.status == "in_progress" {
            return Err(AppError::ValidationError(
                "这次考试还没交卷，交卷后才能评分".to_string(),
            ));
        }
        Ok(())
    }

    /// 按逐题得分重算成绩与参考分；`graded` 为真时成绩已出
    pub async fn recompute(
        &self,
        attempt_id: Id,
        graded: bool,
        grading_error: Option<&str>,
    ) -> AppResult<()> {
        let attempt = self.attempt_row(attempt_id).await?;
        let exam = self.exams().get(attempt.exam_id).await?;
        let scores: HashMap<Id, f64> = self
            .repo
            .responses(attempt_id)
            .await?
            .into_iter()
            .filter_map(|r| r.score.map(|s| (r.item_id, s)))
            .collect();
        let sections = section_scores(&exam, &scores);
        let score = round2(sections.iter().map(|s| s.raw).sum());
        let total = round2(sections.iter().map(|s| s.full).sum());
        let reported = exam.scale.as_ref().map(|scale| {
            let raws: Vec<SectionRaw> = exam
                .sections
                .iter()
                .zip(&sections)
                .map(|(s, score)| SectionRaw {
                    raw: score.raw,
                    full: score.full,
                    conversion: s.conversion.as_ref(),
                })
                .collect();
            report(scale, &raws)
        });
        let mut tx = self.repo.begin().await?;
        ExamAttemptRepository::set_result_conn(
            &mut tx,
            attempt_id,
            score,
            total,
            reported.as_ref(),
            graded,
            grading_error,
        )
        .await?;
        tx.commit().await?;
        if graded {
            self.logger.info(
                "EXAM",
                &format!("成绩已出：作答 {attempt_id}，{score} / {total}"),
            );
            crate::services::plan_exams::on_attempt_graded(&self.pool, &self.logger, attempt_id)
                .await?;
        }
        Ok(())
    }

    /// 已交卷、但有作答还没分数的作答（改了按意思判的填空的答案后要补评的）
    pub async fn attempts_awaiting_judgment(&self, exam_id: Id) -> AppResult<Vec<Id>> {
        let mut ids = Vec::new();
        for attempt in self.repo.list(exam_id).await? {
            if attempt.status == "in_progress" {
                continue;
            }
            if self
                .repo
                .responses(attempt.id)
                .await?
                .iter()
                .any(|r| r.score.is_none())
            {
                ids.push(attempt.id);
            }
        }
        Ok(ids)
    }

    /// 改了一组题的答案或分值以后：已交卷的作答按现在的答案重新判这组的客观题，
    /// 书面 / 口头作答的得分按新旧分值的比例换算，成绩跟着更新（状态、交卷与评分时间不变）。
    /// `changed_item`：改了答案的那道题——要按意思判的填空（D101）原来的判分对着旧答案，清掉分数与评语，
    /// 之后由调用方经 `attempts_awaiting_judgment` 补评。没交卷的作答交卷时才判分，不用管。返回重算了几次作答
    pub async fn regrade_group(
        &self,
        exam_id: Id,
        group_id: Id,
        old_points: f64,
        changed_item: Option<Id>,
    ) -> AppResult<usize> {
        let exam = self.exams().get(exam_id).await?;
        let Some(group) = exam
            .sections
            .iter()
            .flat_map(|s| &s.groups)
            .find(|g| g.group.id == Some(group_id))
        else {
            return Ok(0);
        };
        let points = group.group.points;
        let mut count = 0;
        for attempt in self.repo.list(exam_id).await? {
            if attempt.status == "in_progress" {
                continue;
            }
            let responses: HashMap<Id, _> = self
                .repo
                .responses(attempt.id)
                .await?
                .into_iter()
                .map(|r| (r.item_id, r))
                .collect();
            let mut tx = self.repo.begin().await?;
            let mut touched = false;
            for item in &group.items {
                let Some(r) = responses.get(&item.id) else {
                    continue;
                };
                let graded = grade_item(
                    &group.group.params,
                    &item.content,
                    &item.answer,
                    Some(&r.response),
                    points,
                );
                // 要按意思判的填空改了答案：旧的判分作废，等评分任务重评
                let rejudge = graded.is_none()
                    && changed_item == Some(item.id)
                    && matches!(r.response, ItemResponse::Fill { .. });
                let score = match graded {
                    Some(s) => Some(s),
                    None if rejudge => None,
                    None if old_points > 0.0 => r.score.map(|s| round2(s * points / old_points)),
                    None => r.score,
                };
                let feedback = if rejudge { None } else { r.feedback.as_ref() };
                if rejudge || score != r.score || r.max_score != Some(points) {
                    ExamAttemptRepository::set_score_conn(
                        &mut tx, attempt.id, item.id, score, points, feedback,
                    )
                    .await?;
                    touched = true;
                }
            }
            tx.commit().await?;
            if touched {
                self.recompute(attempt.id, false, attempt.grading_error.as_deref())
                    .await?;
                count += 1;
            }
        }
        if count > 0 {
            self.logger.info(
                "EXAM",
                &format!(
                    "试卷 {exam_id} 的题组 {group_id} 改了答案或分值：重算了 {count} 次作答的成绩"
                ),
            );
        }
        Ok(count)
    }

    fn brief(row: &AttemptRow, sections: Vec<SectionScore>) -> ExamAttemptBrief {
        ExamAttemptBrief {
            id: row.id,
            exam_id: row.exam_id,
            plan_id: row.plan_id,
            status: row.status.clone(),
            score: row.score,
            total: row.total,
            reported: row.reported.clone(),
            sections,
            started_at: row.started_at.clone(),
            submitted_at: row.submitted_at.clone(),
            graded_at: row.graded_at.clone(),
        }
    }

    /// 一次作答：作答、得分、评语；交卷后带标准答案与解析
    pub async fn get(&self, attempt_id: Id) -> AppResult<ExamAttempt> {
        let row = self.attempt_row(attempt_id).await?;
        let exam = self.exams().get(row.exam_id).await?;
        let responses = self.repo.responses(attempt_id).await?;
        let scores: HashMap<Id, f64> = responses
            .iter()
            .filter_map(|r| r.score.map(|s| (r.item_id, s)))
            .collect();
        let submitted = row.status != "in_progress";
        let sections = if submitted {
            section_scores(&exam, &scores)
        } else {
            Vec::new()
        };
        let answers = if submitted {
            exam.sections
                .iter()
                .flat_map(|s| &s.groups)
                .flat_map(|g| &g.items)
                .map(|i| ExamAnswerView {
                    item_id: i.id,
                    answer: i.answer.clone(),
                    explanation: i.explanation.clone(),
                    reference: match &i.content {
                        ItemContent::Write { reference, .. } => reference.clone(),
                        _ => None,
                    },
                })
                .collect()
        } else {
            Vec::new()
        };
        Ok(ExamAttempt {
            brief: Self::brief(&row, sections),
            section_elapsed: row.section_elapsed.clone(),
            listen_plays: row.listen_plays.clone(),
            current_section: row.current_section,
            grading_error: row.grading_error.clone(),
            responses: responses
                .into_iter()
                .map(|r| ExamResponseView {
                    item_id: r.item_id,
                    response: r.response,
                    score: if submitted { r.score } else { None },
                    max_score: if submitted { r.max_score } else { None },
                    feedback: if submitted { r.feedback } else { None },
                })
                .collect(),
            answers,
        })
    }

    /// 一份试卷的全部作答（最早的在前），交卷的带各部分成绩，用于对比
    pub async fn list(&self, exam_id: Id) -> AppResult<Vec<ExamAttemptBrief>> {
        let exam = self.exams().get(exam_id).await?;
        let rows = self.repo.list(exam_id).await?;
        let mut out = Vec::with_capacity(rows.len());
        for row in &rows {
            let sections = if row.status == "in_progress" {
                Vec::new()
            } else {
                let scores: HashMap<Id, f64> = self
                    .repo
                    .responses(row.id)
                    .await?
                    .into_iter()
                    .filter_map(|r| r.score.map(|s| (r.item_id, s)))
                    .collect();
                section_scores(&exam, &scores)
            };
            out.push(Self::brief(row, sections));
        }
        Ok(out)
    }

    /// 放弃一次没交卷的作答
    pub async fn discard(&self, attempt_id: Id) -> AppResult<()> {
        let row = self.attempt_row(attempt_id).await?;
        if row.status != "in_progress" {
            return Err(AppError::ValidationError(
                "已经交卷的成绩不能放弃，可以在成绩记录里删除".to_string(),
            ));
        }
        self.repo.delete(attempt_id).await?;
        Ok(())
    }

    /// 删除一次作答（含成绩）
    pub async fn delete(&self, attempt_id: Id) -> AppResult<()> {
        if !self.repo.delete(attempt_id).await? {
            return Err(AppError::NotFound(
                "这次作答不存在，可能已被删除".to_string(),
            ));
        }
        self.logger.info("EXAM", &format!("删除作答 {attempt_id}"));
        Ok(())
    }
}

/// 作答页不显示书面作答的参考范文
fn hide_reference(content: &ItemContent) -> ItemContent {
    match content {
        ItemContent::Write { prompt, .. } => ItemContent::Write {
            prompt: prompt.clone(),
            reference: None,
        },
        other => other.clone(),
    }
}

#[cfg(test)]
pub(crate) mod tests;
