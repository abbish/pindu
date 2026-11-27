//! 学习计划里的模拟考试（plan exam-library B8）：把试卷排进计划的某一天，到期留在今日任务；
//! 计划内交卷并出了成绩就算完成，计划自动完成也要等它。规则与短文任务一致（暂停 / 结束时的作答转为自由作答）。

use crate::error::{AppError, AppResult};
use crate::logger::Logger;
use crate::repositories::plan_exam_repository::{PlanExamRepository, PlanExamRow};
use crate::repositories::study_plan_repository::StudyPlanRepository;
use crate::types::common::Id;
use crate::types::exam::{AddExamToPlanRequest, PlanExamTask};
use sqlx::SqlitePool;
use std::sync::Arc;

/// 能加 / 改模拟考试的计划状态
const EDITABLE: [&str; 4] = ["Draft", "Pending", "Active", "Paused"];

fn task_of(row: PlanExamRow, today: &str) -> PlanExamTask {
    let status = if row.completed_at.is_some() {
        "completed"
    } else if row.scheduled_date.as_str() == today {
        "due"
    } else if row.scheduled_date.as_str() < today {
        "overdue"
    } else {
        "upcoming"
    };
    PlanExamTask {
        id: row.id,
        plan_id: row.plan_id,
        plan_name: row.plan_name,
        plan_status: row.plan_status,
        exam_id: row.exam_id,
        title: row.title,
        exam_status: row.exam_status,
        scheduled_date: row.scheduled_date,
        status: status.to_string(),
        attempt_id: row.attempt_id,
        completed_at: row.completed_at,
    }
}

fn today() -> String {
    crate::time::format_date(crate::time::local_today())
}

pub struct PlanExamService {
    pool: Arc<SqlitePool>,
    logger: Arc<Logger>,
    repo: PlanExamRepository,
}

impl PlanExamService {
    pub fn new(pool: Arc<SqlitePool>, logger: Arc<Logger>) -> Self {
        let repo = PlanExamRepository::new(pool.clone());
        Self { pool, logger, repo }
    }

    fn plans(&self) -> StudyPlanRepository {
        StudyPlanRepository::new(self.pool.clone(), self.logger.clone())
    }

    pub async fn of_plan(&self, plan_id: Id) -> AppResult<Vec<PlanExamTask>> {
        let today = today();
        Ok(self
            .repo
            .of_plan(plan_id)
            .await?
            .into_iter()
            .map(|r| task_of(r, &today))
            .collect())
    }

    pub async fn of_exam(&self, exam_id: Id) -> AppResult<Vec<PlanExamTask>> {
        let today = today();
        Ok(self
            .repo
            .of_exam(exam_id)
            .await?
            .into_iter()
            .map(|r| task_of(r, &today))
            .collect())
    }

    /// 今天该考的（含过了日期还没考的）
    pub async fn today(&self) -> AppResult<Vec<PlanExamTask>> {
        let today = today();
        Ok(self
            .repo
            .due(&today)
            .await?
            .into_iter()
            .map(|r| task_of(r, &today))
            .collect())
    }

    /// 把试卷排进计划（已在计划里的改日期）；日期不早于今天，计划结束日随之延后
    pub async fn add(&self, request: &AddExamToPlanRequest) -> AppResult<Vec<PlanExamTask>> {
        let date = crate::time::parse_date(request.scheduled_date.trim())
            .ok_or_else(|| AppError::ValidationError("考试日期不正确".to_string()))?;
        if date < crate::time::local_today() {
            return Err(AppError::ValidationError(
                "考试日期不能早于今天".to_string(),
            ));
        }
        crate::services::exam::ExamService::new(self.pool.clone(), self.logger.clone())
            .get(request.exam_id)
            .await?;
        let plans = self.plans();
        let mut tx = crate::services::srs::begin_write(&self.pool).await?;
        let status = plans
            .find_unified_status_conn(&mut tx, request.plan_id)
            .await?
            .ok_or_else(|| AppError::NotFound("学习计划不存在，可能已被删除".to_string()))?;
        if !EDITABLE.contains(&status.as_str()) {
            return Err(AppError::ValidationError(
                "这个学习计划已经结束，不能再加模拟考试".to_string(),
            ));
        }
        let date = crate::time::format_date(date);
        PlanExamRepository::upsert_conn(&mut tx, request.plan_id, request.exam_id, &date).await?;
        PlanExamRepository::extend_end_date_conn(&mut tx, request.plan_id).await?;
        tx.commit().await?;
        self.logger.info(
            "PLAN",
            &format!(
                "计划 {} 加了模拟考试：试卷 {}，{date}",
                request.plan_id, request.exam_id
            ),
        );
        self.of_plan(request.plan_id).await
    }

    /// 从计划里去掉（考过的作答留作自由作答）；去掉后看计划能否自动完成
    pub async fn remove(&self, plan_id: Id, exam_id: Id) -> AppResult<Vec<PlanExamTask>> {
        let plans = self.plans();
        let mut tx = crate::services::srs::begin_write(&self.pool).await?;
        if !PlanExamRepository::remove_conn(&mut tx, plan_id, exam_id).await? {
            return Err(AppError::NotFound("计划里没有这份试卷".to_string()));
        }
        crate::services::plan_passages::try_auto_complete_conn(&plans, &mut tx, plan_id).await?;
        tx.commit().await?;
        self.of_plan(plan_id).await
    }

    /// 计划内开始考试前：计划可以练习、试卷在计划里；待开始的计划第一次练习时转进行中
    pub async fn check_start(&self, plan_id: Id, exam_id: Id) -> AppResult<()> {
        let plans = self.plans();
        let mut tx = crate::services::srs::begin_write(&self.pool).await?;
        let status = plans
            .find_unified_status_conn(&mut tx, plan_id)
            .await?
            .ok_or_else(|| AppError::NotFound("学习计划不存在，可能已被删除".to_string()))?;
        if !matches!(status.as_str(), "Pending" | "Active") {
            return Err(AppError::ValidationError(
                "这个学习计划已暂停或已结束，不能考试".to_string(),
            ));
        }
        if PlanExamRepository::open_item_conn(&mut tx, plan_id, exam_id)
            .await?
            .is_none()
        {
            return Err(AppError::ValidationError(
                "这份试卷不在这个学习计划里".to_string(),
            ));
        }
        crate::services::plan_passages::auto_start_conn(
            &plans,
            &mut tx,
            plan_id,
            crate::time::local_today(),
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// 删除试卷前：没结束的计划用着时不能删
    pub async fn check_exam_unused(&self, exam_id: Id) -> AppResult<()> {
        let plans = self.repo.unfinished_plans_using_exam(exam_id).await?;
        if plans.is_empty() {
            Ok(())
        } else {
            Err(AppError::ValidationError(format!(
                "这份试卷在计划「{}」里，计划还没结束；先从计划里去掉再删除",
                plans.join("」「")
            )))
        }
    }
}

/// 一次作答出了成绩：是计划内的就把那项标记完成，再看计划能否自动完成；
/// 计划已暂停 / 结束，或计划里已经没有这份试卷：作答转为自由作答
pub async fn on_attempt_graded(
    pool: &Arc<SqlitePool>,
    logger: &Arc<Logger>,
    attempt_id: Id,
) -> AppResult<()> {
    let attempt =
        crate::repositories::exam_attempt_repository::ExamAttemptRepository::new(pool.clone())
            .find(attempt_id)
            .await?;
    let Some(attempt) = attempt else {
        return Ok(());
    };
    let Some(plan_id) = attempt.plan_id else {
        return Ok(());
    };
    let plans = StudyPlanRepository::new(pool.clone(), logger.clone());
    let mut tx = crate::services::srs::begin_write(pool).await?;
    let status = plans.find_unified_status_conn(&mut tx, plan_id).await?;
    let item = PlanExamRepository::open_item_conn(&mut tx, plan_id, attempt.exam_id).await?;
    match (status.as_deref(), item) {
        (Some("Pending" | "Active"), Some((item_id, completed))) => {
            if completed.is_none() {
                PlanExamRepository::mark_completed_conn(&mut tx, item_id, attempt_id).await?;
                crate::services::plan_passages::try_auto_complete_conn(&plans, &mut tx, plan_id)
                    .await?;
            }
        }
        _ => PlanExamRepository::detach_attempt_conn(&mut tx, attempt_id).await?,
    }
    tx.commit().await?;
    Ok(())
}
