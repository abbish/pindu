//! 写作与口语评分（plan exam-library B6）：交卷后在后台评分。
//! - 书面作答：AI 按题组的评分标准逐维打分；
//! - 口头作答·回答：录音在本机转写（语音输入模型），再由 AI 按评分标准评；
//! - 口头作答·朗读：本机发音评估（发音评估模型），分数按 0–100 折算。
//! - 填空里的问答题与长答案（`exam::grade::fill_needs_judgment`）和参考答案对不上时：AI 对照参考答案按意思判（一个维度「答案」）。
//!
//! 录音存在 `<数据目录>/exams/attempts/<作答编号>/<题目编号>.wav`（16kHz 单声道 16 位 PCM）。
//! 评分失败的题按 0 分计、记下原因，可以「重新评分」。

use crate::agent::exam_tasks;
use crate::agent::AgentPaths;
use crate::error::{AppError, AppResult};
use crate::exam::grade::{grade_item, rubric_points};
use crate::logger::Logger;
use crate::repositories::exam_attempt_repository::ExamAttemptRepository;
use crate::services::agent_settings::{AgentSettingsService, AgentTaskKind};
use crate::services::exam::ExamService;
use crate::services::exam_attempt::ExamAttemptService;
use crate::services::prompt_profile::PromptProfileService;
use crate::types::common::Id;
use crate::types::exam::{
    Criterion, CriterionScore, GroupParams, ItemAnswer, ItemContent, ItemResponse,
    ResponseFeedback, Rubric, SpeakMode,
};
use serde::Deserialize;
use sqlx::SqlitePool;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Manager};

/// 一道录音题最长多少秒（转写一次最多 60 秒，长了分段）
const MAX_RECORDING_SECONDS: usize = 600;
const SAMPLE_RATE: u32 = 16_000;

pub fn attempt_dir(data_dir: &Path, attempt_id: Id) -> PathBuf {
    data_dir
        .join("exams")
        .join("attempts")
        .join(attempt_id.to_string())
}

fn recording_path(data_dir: &Path, attempt_id: Id, item_id: Id) -> PathBuf {
    attempt_dir(data_dir, attempt_id).join(format!("{item_id}.wav"))
}

/// 删掉一次作答的录音（删作答、放弃、删试卷时）；删不掉只占空间，记一条警告
pub fn remove_attempt_files(app: &AppHandle, attempt_id: Id) {
    let dir = attempt_dir(&crate::app_paths::dirs(app).data, attempt_id);
    if let Err(e) = std::fs::remove_dir_all(&dir) {
        if e.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!(component = "EXAM", "作答 {attempt_id} 的录音没删掉：{e}");
        }
    }
}

fn wav_bytes(samples: &[i16]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // 单声道
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

/// WAV 文件 → 16 位样本（只认自己写的格式：44 字节头 + PCM）
fn read_wav(path: &Path) -> AppResult<Vec<i16>> {
    let bytes =
        std::fs::read(path).map_err(|e| AppError::NotFound(format!("录音找不到了：{e}")))?;
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" {
        return Err(AppError::InternalError("录音文件格式不对".to_string()));
    }
    Ok(bytes[44..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| i16::from_le_bytes(*c))
        .collect())
}

/// 保存一道口头作答的录音，并把作答记成这份录音
pub async fn save_recording(
    app: &AppHandle,
    attempt_id: Id,
    item_id: Id,
    audio: &str,
) -> AppResult<String> {
    let samples = crate::handlers::pronunciation::decode_pcm(audio)?;
    if samples.len() > MAX_RECORDING_SECONDS * SAMPLE_RATE as usize {
        return Err(AppError::ValidationError(format!(
            "一道题最多录 {} 分钟",
            MAX_RECORDING_SECONDS / 60
        )));
    }
    if samples.len() < (SAMPLE_RATE / 5) as usize {
        return Err(AppError::ValidationError(
            "录音太短了，再录一遍".to_string(),
        ));
    }
    let data = crate::app_paths::dirs(app).data;
    let path = recording_path(&data, attempt_id, item_id);
    let file = format!("{item_id}.wav");
    // 先确认这次作答还能改、题目是口头作答，再写文件
    let pool = Arc::new(app.state::<SqlitePool>().inner().clone());
    let logger = Arc::new(app.state::<Logger>().inner().clone());
    let attempts = ExamAttemptService::new(pool, logger);
    attempts
        .save(&crate::types::exam::SaveExamResponsesRequest {
            attempt_id,
            responses: vec![crate::types::exam::ResponseInput {
                item_id,
                response: Some(ItemResponse::Speak {
                    file: Some(file.clone()),
                    transcript: None,
                }),
            }],
            section_elapsed: Default::default(),
            listen_plays: Default::default(),
            current_section: None,
        })
        .await?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| AppError::InternalError(format!("没能保存录音：{e}")))?;
    }
    std::fs::write(&path, wav_bytes(&samples))
        .map_err(|e| AppError::InternalError(format!("没能保存录音：{e}")))?;
    Ok(file)
}

/// 读一道题的录音（回看时播放），返回 WAV 的 base64
pub fn recording_base64(app: &AppHandle, attempt_id: Id, item_id: Id) -> AppResult<String> {
    use base64::Engine;
    let path = recording_path(&crate::app_paths::dirs(app).data, attempt_id, item_id);
    let bytes =
        std::fs::read(&path).map_err(|_| AppError::NotFound("这道题没有录音".to_string()))?;
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
}

/// 提交评分任务（交卷后、重新评分）
/// `only_missing`：只评还没分数的题（改了按意思判的填空的答案后补评）；否则全部重评
pub fn start_job(app: &AppHandle, attempt_id: Id, only_missing: bool) -> AppResult<String> {
    use crate::jobs::{JobLink, JobModule, JobSpec, Jobs, Lane};
    let paths = crate::handlers::agent_paths(app)?;
    let data = crate::app_paths::dirs(app).data;
    let pool = Arc::new(app.state::<SqlitePool>().inner().clone());
    let logger = Arc::new(app.state::<Logger>().inner().clone());
    let spec = JobSpec {
        kind: "exam_grade",
        module: Some(JobModule::Exams),
        title: "模拟考试评分".to_string(),
        lane: Lane::Agent,
        detached: true,
        link: Some(JobLink::new(
            "exam-practice",
            serde_json::json!({ "attemptId": attempt_id }),
        )),
    };
    let jobs = app.state::<Jobs>();
    // 同一次作答已经在评分：不再开第二个（两边会同时写逐题得分）
    let grading = jobs.list().into_iter().any(|j| {
        j.kind == "exam_grade"
            && matches!(
                j.status,
                crate::jobs::JobStatus::Queued | crate::jobs::JobStatus::Running
            )
            && j.link
                .as_ref()
                .and_then(|l| l.params.get("attemptId"))
                .and_then(|v| v.as_i64())
                == Some(attempt_id)
    });
    if grading {
        return Err(AppError::ValidationError(
            "这次考试正在评分，等评完再重新评分".to_string(),
        ));
    }
    Ok(jobs.spawn(spec, move |ctx| async move {
        let grader = ExamGradingService::new(pool.clone(), logger.clone());
        if let Err(e) = grader
            .grade(attempt_id, only_missing, &paths, &data, || {
                ctx.is_cancelled()
            })
            .await
        {
            // 没交卷（或已被删掉）的作答不出成绩：出成绩会把它标成已评分
            let submitted = ExamAttemptRepository::new(pool.clone())
                .find(attempt_id)
                .await
                .ok()
                .flatten()
                .is_some_and(|a| a.status != "in_progress");
            if !submitted {
                return Err(e);
            }
            // 不管哪一步出错（含取消）都要出成绩：没评上的按 0 分记、写明原因，可以重新评分；
            // 不能让这次作答一直停在「评分中」
            let reason = if ctx.is_cancelled() {
                "评分被取消了，可以重新评分".to_string()
            } else {
                format!("没有评完：{}", e.user_message())
            };
            if let Err(err) =
                crate::services::exam_attempt::ExamAttemptService::new(pool, logger.clone())
                    .recompute(attempt_id, true, Some(&reason))
                    .await
            {
                logger.warn(
                    "EXAM",
                    &format!("作答 {attempt_id} 评分出错后没能出成绩"),
                    Some(&err.to_string()),
                );
            }
            return Err(e);
        }
        Ok(serde_json::json!({ "attemptId": attempt_id }))
    }))
}

/// `submit_exam_grade` 的一条
#[derive(Debug, Deserialize)]
struct GradeEntry {
    index: usize,
    criteria: Vec<CriterionEntry>,
    comment: String,
    #[serde(default)]
    suggestion: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CriterionEntry {
    name: String,
    score: f64,
}

#[derive(Debug, Deserialize)]
struct GradeSubmission {
    #[serde(default)]
    expected_count: Option<usize>,
    grades: Vec<GradeEntry>,
}

/// 要 AI 评的一道题
struct ToGrade {
    item_id: Id,
    /// 按意思判的填空：没评上时按参考答案判为 0 分（写明原因），不留成「评分中」
    fill: bool,
    points: f64,
    rubric: Rubric,
    block: String,
    transcript: Option<String>,
}

/// 按维度名（或顺序）对上评分标准，夹到每维满分
fn criterion_scores(rubric: &Rubric, entries: &[CriterionEntry]) -> Vec<CriterionScore> {
    rubric
        .criteria
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let score = entries
                .iter()
                .find(|e| e.name.trim().eq_ignore_ascii_case(c.name.trim()))
                .or_else(|| entries.get(i))
                .map(|e| e.score)
                .unwrap_or(0.0)
                .clamp(0.0, c.max);
            CriterionScore {
                name: c.name.clone(),
                score,
                max: c.max,
            }
        })
        .collect()
}

pub struct ExamGradingService {
    pool: Arc<SqlitePool>,
    logger: Arc<Logger>,
}

impl ExamGradingService {
    pub fn new(pool: Arc<SqlitePool>, logger: Arc<Logger>) -> Self {
        Self { pool, logger }
    }

    /// 评这次作答的书面 / 口头作答，写进逐题得分，再出成绩
    pub async fn grade(
        &self,
        attempt_id: Id,
        only_missing: bool,
        paths: &AgentPaths,
        data_dir: &Path,
        cancelled: impl Fn() -> bool,
    ) -> AppResult<()> {
        let repo = ExamAttemptRepository::new(self.pool.clone());
        let attempt = repo
            .find(attempt_id)
            .await?
            .ok_or_else(|| AppError::NotFound("这次作答不存在，可能已被删除".to_string()))?;
        if attempt.status == "in_progress" {
            return Err(AppError::ValidationError("还没交卷".to_string()));
        }
        let exam = ExamService::new(self.pool.clone(), self.logger.clone())
            .get(attempt.exam_id)
            .await?;
        let responses = repo.responses(attempt_id).await?;
        let mut errors: Vec<String> = Vec::new();
        let mut to_grade: Vec<ToGrade> = Vec::new();
        let mut scored: Vec<(Id, f64, f64, ResponseFeedback)> = Vec::new();

        for g in exam.sections.iter().flat_map(|s| &s.groups) {
            let points = g.group.points;
            for item in &g.items {
                let Some(response) = responses.iter().find(|r| r.item_id == item.id) else {
                    continue;
                };
                if only_missing && response.score.is_some() {
                    continue;
                }
                match (&g.group.params, &item.content, &response.response) {
                    (
                        GroupParams::Write {
                            rubric,
                            min_words,
                            max_words,
                        },
                        ItemContent::Write { prompt, reference },
                        ItemResponse::Write { text },
                    ) => {
                        if text.trim().is_empty() {
                            scored.push((item.id, 0.0, points, empty_feedback()));
                            continue;
                        }
                        let block = grade_block(
                            prompt,
                            rubric,
                            &word_limits(*min_words, *max_words),
                            reference.as_deref(),
                            "学习者写的",
                            text,
                        );
                        to_grade.push(ToGrade {
                            item_id: item.id,
                            points,
                            fill: false,
                            rubric: rubric.clone(),
                            block,
                            transcript: None,
                        });
                    }
                    (
                        GroupParams::Speak {
                            mode,
                            rubric,
                            speak_sec,
                            ..
                        },
                        ItemContent::Speak { prompt, text },
                        ItemResponse::Speak { file, .. },
                    ) => {
                        let Some(file) = file else {
                            scored.push((item.id, 0.0, points, empty_feedback()));
                            continue;
                        };
                        let path = attempt_dir(data_dir, attempt_id).join(file);
                        let samples = match read_wav(&path) {
                            Ok(s) => s,
                            Err(e) => {
                                errors.push(e.user_message());
                                continue;
                            }
                        };
                        match mode {
                            SpeakMode::ReadAloud => {
                                match self
                                    .assess_reading(
                                        data_dir,
                                        text.as_deref().unwrap_or(""),
                                        &samples,
                                    )
                                    .await
                                {
                                    Ok((score, feedback)) => {
                                        // 朗读按发音评估的 0–100 折算成这道题的分
                                        let s = crate::exam::grade::round2(score / 100.0 * points);
                                        scored.push((item.id, s, points, feedback));
                                    }
                                    Err(e) => errors.push(e.user_message()),
                                }
                            }
                            SpeakMode::Respond => {
                                let transcript = match self.transcribe(data_dir, &samples).await {
                                    Ok(t) => t,
                                    Err(e) => {
                                        errors.push(e.user_message());
                                        continue;
                                    }
                                };
                                if transcript.split_whitespace().count() < 3 {
                                    let mut fb = empty_feedback();
                                    fb.transcript = Some(transcript);
                                    scored.push((item.id, 0.0, points, fb));
                                    continue;
                                }
                                let Some(rubric) = rubric else {
                                    errors.push("回答题缺少评分标准".to_string());
                                    continue;
                                };
                                let block = grade_block(
                                    prompt,
                                    rubric,
                                    &format!("作答时间上限 {speak_sec} 秒"),
                                    None,
                                    "学习者说的（语音转写）",
                                    &transcript,
                                );
                                to_grade.push(ToGrade {
                                    item_id: item.id,
                                    fill: false,
                                    points,
                                    rubric: rubric.clone(),
                                    block,
                                    transcript: Some(transcript),
                                });
                            }
                        }
                    }
                    (
                        GroupParams::Fill {
                            layout, max_words, ..
                        },
                        ItemContent::Fill { blank, text },
                        ItemResponse::Fill { text: given },
                    ) => {
                        // 一字不差的、空着的、超字数的代码已经判过；只评要按意思判的
                        if grade_item(
                            &g.group.params,
                            &item.content,
                            &item.answer,
                            Some(&response.response),
                            points,
                        )
                        .is_some()
                        {
                            continue;
                        }
                        let ItemAnswer::Fill { accepted } = &item.answer else {
                            continue;
                        };
                        let question = fill_question(text.as_deref().or(layout.as_deref()), *blank);
                        to_grade.push(ToGrade {
                            item_id: item.id,
                            fill: true,
                            points,
                            rubric: fill_rubric(),
                            block: fill_block(&question, accepted, *max_words, given),
                            transcript: None,
                        });
                    }
                    _ => {}
                }
            }
        }

        if !to_grade.is_empty() {
            if cancelled() {
                return Err(AppError::ExternalServiceError(format!(
                    "{}：用户取消了本次任务",
                    crate::agent::session::CANCELLED
                )));
            }
            match self
                .grade_with_ai(
                    &to_grade,
                    exam.direction.exam_style.as_deref(),
                    paths,
                    &cancelled,
                )
                .await
            {
                Ok(results) => {
                    for (k, g) in to_grade.iter().enumerate() {
                        match results.iter().find(|r| r.index == k + 1) {
                            Some(r) => {
                                let criteria = criterion_scores(&g.rubric, &r.criteria);
                                let scores: Vec<f64> = criteria.iter().map(|c| c.score).collect();
                                let score = rubric_points(&g.rubric, &scores, g.points);
                                scored.push((
                                    g.item_id,
                                    score,
                                    g.points,
                                    ResponseFeedback {
                                        criteria,
                                        comment: Some(r.comment.trim().to_string()),
                                        suggestion: r
                                            .suggestion
                                            .as_deref()
                                            .map(str::trim)
                                            .filter(|s| !s.is_empty())
                                            .map(str::to_string),
                                        transcript: g.transcript.clone(),
                                        pronunciation: None,
                                    },
                                ));
                            }
                            None => {
                                errors.push("有一道题没评出分数".to_string());
                                if g.fill {
                                    scored.push(fill_unjudged(g, "这道题没评出分数"));
                                }
                            }
                        }
                    }
                }
                Err(e) => {
                    let reason = e.user_message();
                    for g in to_grade.iter().filter(|g| g.fill) {
                        scored.push(fill_unjudged(g, &reason));
                    }
                    errors.push(reason);
                }
            }
        }

        let mut tx = repo.begin().await?;
        for (item_id, score, max, feedback) in &scored {
            ExamAttemptRepository::set_score_conn(
                &mut tx,
                attempt_id,
                *item_id,
                Some(*score),
                *max,
                Some(feedback),
            )
            .await?;
        }
        tx.commit().await?;
        let error = (!errors.is_empty()).then(|| {
            let mut unique = errors.clone();
            unique.dedup();
            unique.join("；")
        });
        if let Some(e) = &error {
            self.logger.warn(
                "EXAM",
                &format!("作答 {attempt_id} 有题没评上分，按 0 分计"),
                Some(e),
            );
        }
        ExamAttemptService::new(self.pool.clone(), self.logger.clone())
            .recompute(attempt_id, true, error.as_deref())
            .await
    }

    async fn grade_with_ai(
        &self,
        items: &[ToGrade],
        exam_style: Option<&str>,
        paths: &AgentPaths,
        cancelled: &impl Fn() -> bool,
    ) -> AppResult<Vec<GradeEntry>> {
        let profile = PromptProfileService::load(&self.pool).await?;
        let model = AgentSettingsService::new(self.pool.clone(), self.logger.clone())
            .model_for(AgentTaskKind::Exam, None)
            .await?;
        let answers: Vec<String> = items
            .iter()
            .enumerate()
            .map(|(i, g)| format!("### 第 {} 题\n{}", i + 1, g.block))
            .collect();
        let details = exam_tasks::run_submit(
            paths,
            &exam_tasks::exam_grade_task(&profile),
            &model,
            &exam_tasks::grade_message(exam_style, items.len(), &answers.join("\n\n")),
            "submit_exam_grade",
            &self.logger,
            cancelled,
            "没有评出分数，请再试一次",
        )
        .await?;
        let sub: GradeSubmission = serde_json::from_value(details)
            .map_err(|e| AppError::ExternalServiceError(format!("评分的格式不对：{e}")))?;
        // 工具按 expected_count 核对过题号；模型抄错题数时，题号对不上的题不采用（按 0 分记，可以重新评分）
        if sub.expected_count != Some(items.len()) {
            self.logger.warn(
                "EXAM",
                "评分提交的题数和要评的不一样",
                Some(&format!(
                    "要评 {} 题，expected_count {:?}",
                    items.len(),
                    sub.expected_count
                )),
            );
        }
        Ok(sub.grades)
    }

    /// 转写一段录音（英文），超过一次能转的长度时分段
    async fn transcribe(&self, data_dir: &Path, samples: &[i16]) -> AppResult<String> {
        if !crate::dictation::ready(data_dir) {
            return Err(AppError::NotFound(
                "口语题要先在「设置 → 本机模型」里下载语音输入模型".to_string(),
            ));
        }
        let chunk = (crate::dictation::MAX_SECONDS - 5) * SAMPLE_RATE as usize;
        let mut parts = Vec::new();
        for piece in samples.chunks(chunk) {
            let floats: Vec<f32> = piece.iter().map(|v| *v as f32 / 32768.0).collect();
            let dir = data_dir.to_path_buf();
            let text = tokio::task::spawn_blocking(move || {
                crate::dictation::transcribe(&dir, &floats, crate::dictation::Language::En)
            })
            .await
            .map_err(|e| AppError::InternalError(format!("转写中断：{e}")))??;
            if !text.trim().is_empty() {
                parts.push(text.trim().to_string());
            }
        }
        Ok(parts.join(" "))
    }

    /// 朗读题：本机发音评估，返回 0–100 的分数与评语
    async fn assess_reading(
        &self,
        data_dir: &Path,
        text: &str,
        samples: &[i16],
    ) -> AppResult<(f64, ResponseFeedback)> {
        if !crate::pronunciation::model::ready(data_dir) {
            return Err(AppError::NotFound(
                "朗读题要先在「设置 → 本机模型」里下载发音评估模型".to_string(),
            ));
        }
        // 发音评估一次最多 20 秒：只评前 20 秒
        let max = 20 * SAMPLE_RATE as usize;
        let floats: Vec<f32> = samples
            .iter()
            .take(max)
            .map(|v| *v as f32 / 32768.0)
            .collect();
        let path = crate::pronunciation::model::path(data_dir);
        let text_for_check = text.to_string();
        let text = text.to_string();
        let assessment = tokio::task::spawn_blocking(move || {
            crate::pronunciation::assess(&path, &text, &floats)
        })
        .await
        .map_err(|e| AppError::InternalError(format!("发音评估中断：{e}")))??;
        // 发音评估是把要读的文字硬对到录音上，读了别的话也会给分：
        // 语音输入模型在时再转写一遍，没读出要读的词按比例扣
        let heard = if assessment.voiced && crate::dictation::ready(data_dir) {
            let clip = &samples[..samples.len().min(max)];
            match self.transcribe(data_dir, clip).await {
                Ok(t) => Some(t),
                Err(e) => {
                    self.logger.warn(
                        "EXAM",
                        "朗读题转写失败，只按发音评估",
                        Some(&e.user_message()),
                    );
                    None
                }
            }
        } else {
            None
        };
        let coverage = heard
            .as_deref()
            .map(|t| reading_coverage(&text_for_check, t));
        let pronunciation = if assessment.voiced {
            assessment.score.unwrap_or(0) as f64
        } else {
            0.0
        };
        let off_text = coverage.is_some_and(|c| c < READ_COVERAGE_OK);
        let score = match coverage {
            Some(c) if off_text => (pronunciation * c).round(),
            _ => pronunciation,
        };
        let weak: Vec<String> = assessment
            .words
            .iter()
            .filter(|w| w.score.is_some_and(|s| s < 60))
            .map(|w| w.word.clone())
            .take(5)
            .collect();
        let comment = if !assessment.voiced {
            "没有听到朗读的声音".to_string()
        } else if off_text {
            format!(
                "读的内容和要读的句子对不上，只读出了约 {:.0}% 的词，发音分按这个比例扣减",
                coverage.unwrap_or(0.0) * 100.0
            )
        } else if weak.is_empty() {
            format!("发音评估 {score:.0} 分，读得清楚")
        } else {
            format!(
                "发音评估 {score:.0} 分；这几个词可以再读准一些：{}",
                weak.join("、")
            )
        };
        Ok((
            score,
            ResponseFeedback {
                comment: Some(comment),
                pronunciation: Some(score),
                transcript: heard.filter(|_| off_text),
                ..Default::default()
            },
        ))
    }
}

/// 朗读题读出了这么多比例的词就算读的是这句（转写偶尔认错小词）
const READ_COVERAGE_OK: f64 = 0.8;

/// 要读的句子里有多少比例的词在转写里出现（不计顺序，同一个词出现几次算几次）
fn reading_coverage(text: &str, transcript: &str) -> f64 {
    fn words(s: &str) -> Vec<String> {
        s.split(|c: char| !c.is_ascii_alphanumeric() && c != '\'')
            .map(|w| w.trim_matches('\'').to_ascii_lowercase().replace('\'', ""))
            .filter(|w| !w.is_empty())
            .collect()
    }
    let target = words(text);
    if target.is_empty() {
        return 1.0;
    }
    let mut heard: HashMap<String, usize> = HashMap::new();
    for w in words(transcript) {
        *heard.entry(w).or_default() += 1;
    }
    let matched = target
        .iter()
        .filter(|w| match heard.get_mut(w.as_str()) {
            Some(n) if *n > 0 => {
                *n -= 1;
                true
            }
            _ => false,
        })
        .count();
    matched as f64 / target.len() as f64
}

fn empty_feedback() -> ResponseFeedback {
    ResponseFeedback {
        comment: Some("没有作答内容，这道题按 0 分计".to_string()),
        ..Default::default()
    }
}

fn word_limits(min: Option<u32>, max: Option<u32>) -> String {
    match (min, max) {
        (Some(a), Some(b)) => format!("字数要求 {a}–{b} 词"),
        (Some(a), None) => format!("字数要求至少 {a} 词"),
        (None, Some(b)) => format!("字数要求最多 {b} 词"),
        (None, None) => String::new(),
    }
}

/// 按意思判的填空没评上（没连 AI、出错）：和参考答案对不上，先按 0 分记、写明原因，重新评分时再判
fn fill_unjudged(g: &ToGrade, reason: &str) -> (Id, f64, f64, ResponseFeedback) {
    (
        g.item_id,
        0.0,
        g.points,
        ResponseFeedback {
            comment: Some(format!(
                "和参考答案不一样，没能按意思判分（{reason}），先按 0 分计；可以重新评分"
            )),
            ..Default::default()
        },
    )
}

/// 填空 / 问答题按意思判的评分标准：一个维度「答案」，满分 2
fn fill_rubric() -> Rubric {
    Rubric {
        criteria: vec![Criterion {
            name: "答案".to_string(),
            max: 2.0,
            descriptors: Some(
                "2 = 意思和参考答案一致、回答了题目问的；1 = 方向对但缺了关键信息，或有影响理解的拼写 / 语法错误；0 = 不对或没回答题目问的"
                    .to_string(),
            ),
        }],
    }
}

/// 这一空所在的题目：本题那句话，或版式里含这一空的那一段；这一空写成 ____，别的空写成 (…)
pub(crate) fn fill_question(source: Option<&str>, blank: u32) -> String {
    let marker = format!("[[{blank}]]");
    let Some(source) = source else {
        return "____".to_string();
    };
    let part = source
        .split("\n\n")
        .find(|p| p.contains(&marker))
        .unwrap_or(source);
    let part = if part.chars().count() > 600 {
        // 段落太长：只取这一空所在的那一行
        part.lines().find(|l| l.contains(&marker)).unwrap_or(part)
    } else {
        part
    };
    let mut out = part.replace(&marker, "____");
    while let Some(start) = out.find("[[") {
        let Some(len) = out[start..].find("]]") else {
            break;
        };
        out.replace_range(start..start + len + 2, "(…)");
    }
    out.trim().to_string()
}

fn fill_block(question: &str, accepted: &[String], max_words: Option<u32>, given: &str) -> String {
    let mut lines = vec![
        format!("题目（填空 / 问答，学习者的回答填在 ____ 处）：{question}"),
        format!("参考答案（任一种都对）：{}", accepted.join(" / ")),
        format!(
            "评分维度：\n- 答案（满分 2）：{}",
            fill_rubric().criteria[0]
                .descriptors
                .as_deref()
                .unwrap_or("")
        ),
    ];
    if let Some(m) = max_words {
        lines.push(format!("每空最多 {m} 个词"));
    }
    lines.push(format!("学习者写的：{}", given.trim()));
    lines.join("\n")
}

fn grade_block(
    prompt: &str,
    rubric: &Rubric,
    limits: &str,
    reference: Option<&str>,
    label: &str,
    answer: &str,
) -> String {
    let criteria: Vec<String> = rubric
        .criteria
        .iter()
        .map(|c| {
            format!(
                "- {}（满分 {}）{}",
                c.name,
                c.max,
                c.descriptors
                    .as_deref()
                    .map(|d| format!("：{d}"))
                    .unwrap_or_default()
            )
        })
        .collect();
    let mut lines = vec![
        format!("题目：{prompt}"),
        format!("评分维度：\n{}", criteria.join("\n")),
    ];
    if !limits.is_empty() {
        lines.push(limits.to_string());
    }
    if let Some(r) = reference.filter(|r| !r.trim().is_empty()) {
        lines.push(format!("参考范文：{r}"));
    }
    lines.push(format!(
        "{label}（{} 词）：\n{}",
        answer.split_whitespace().count(),
        answer.trim()
    ));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::exam::Criterion;

    /// 填空按意思判时给模型看的题目：这一空写成 ____，别的空写成 (…)，长版式只取这一段
    #[test]
    fn fill_question_shows_the_blank_in_its_paragraph() {
        assert_eq!(
            fill_question(Some("What is Mai's shirt made of? [[1]]"), 1),
            "What is Mai's shirt made of? ____"
        );
        let layout =
            "Notes\n\n1. Where does she live? [[1]]\n2. Her pet is a [[2]].\n\nOther part [[3]]";
        assert_eq!(
            fill_question(Some(layout), 2),
            "1. Where does she live? (…)\n2. Her pet is a ____."
        );
        assert_eq!(fill_question(None, 1), "____");
        let block = fill_block(
            "Q? ____",
            &["cotton".into(), "It's cotton".into()],
            None,
            " made of cotton ",
        );
        assert!(block.contains("参考答案（任一种都对）：cotton / It's cotton"));
        assert!(block.ends_with("学习者写的：made of cotton"));
    }

    /// 回归（走查）：朗读题读了别的话，发音评估仍给 80 分
    #[test]
    fn reading_coverage_tells_reading_the_sentence_from_saying_something_else() {
        let text = "My new white T-shirt is made of cotton, and it is very soft.";
        // 照读，转写有小出入
        let ok = reading_coverage(
            text,
            "my new white t shirt is made of cotton and it's very soft",
        );
        assert!(ok >= READ_COVERAGE_OK, "{ok}");
        // 说的是别的
        let off = reading_coverage(
            text,
            "My favorite clothes are my blue school shirt and my white cotton coat.",
        );
        assert!(off < 0.5, "{off}");
        assert_eq!(reading_coverage("", "anything"), 1.0);
    }

    #[test]
    fn criterion_scores_match_by_name_then_order_and_clamp() {
        let rubric = Rubric {
            criteria: vec![
                Criterion {
                    name: "Task".into(),
                    max: 9.0,
                    descriptors: None,
                },
                Criterion {
                    name: "Lexis".into(),
                    max: 9.0,
                    descriptors: None,
                },
            ],
        };
        let entries = vec![
            CriterionEntry {
                name: "lexis".into(),
                score: 12.0,
            },
            CriterionEntry {
                name: "Task".into(),
                score: 6.5,
            },
        ];
        let scores = criterion_scores(&rubric, &entries);
        assert_eq!(scores[0].score, 6.5);
        assert_eq!(scores[1].score, 9.0);
        // 名字对不上时按顺序
        let scores = criterion_scores(
            &rubric,
            &[CriterionEntry {
                name: "x".into(),
                score: 3.0,
            }],
        );
        assert_eq!((scores[0].score, scores[1].score), (3.0, 0.0));
    }

    #[test]
    fn recordings_round_trip_as_wav() {
        let dir = std::env::temp_dir().join(format!("exam-wav-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("1.wav");
        let samples: Vec<i16> = (0..1600).map(|i| (i % 300) as i16 - 150).collect();
        std::fs::write(&path, wav_bytes(&samples)).unwrap();
        assert_eq!(read_wav(&path).unwrap(), samples);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
