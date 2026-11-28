use super::*;
use crate::services::exam::ExamService;
use crate::services::plan_exams::PlanExamService;
use crate::test_support::{memory_pool, seed_schedule, test_logger};
use crate::types::exam::{
    AddExamToPlanRequest, CreateExamRequest, ExamDirection, ExamOutline, ItemAnswer, ItemDraft,
    ResponseInput, SaveExamOutlineRequest, Skill, UpdateExamItemRequest,
};
use serde_json::json;

/// 一份两部分的试卷：阅读（判断 2 题，每题 2 分）+ 写作（1 题 10 分），参考分按比例换成 100；题目都出好
async fn ready_exam(pool: &Arc<SqlitePool>) -> ExamDetail {
    let exams = ExamService::new(pool.clone(), test_logger());
    let exam = exams
        .create(&CreateExamRequest {
            title: Some("测验".into()),
            direction: ExamDirection {
                skills: vec![Skill::Reading, Skill::Writing],
                ..Default::default()
            },
            copy_from_exam_id: None,
        })
        .await
        .unwrap();
    let outline: ExamOutline = serde_json::from_value(json!({
        "sections": [
            { "skill": "reading", "title": "Reading", "timeLimitSec": 600,
              "conversion": { "kind": "linear", "max": 60 },
              "groups": [{ "typeName": "判断", "params": { "prototype": "select", "options": ["True", "False"] },
                           "count": 2, "points": 2 }] },
            { "skill": "writing", "title": "Writing",
              "conversion": { "kind": "linear", "max": 40 },
              "groups": [{ "typeName": "写作", "params": { "prototype": "write",
                           "rubric": { "criteria": [{ "name": "内容", "max": 5 }, { "name": "语言", "max": 5 }] } },
                           "count": 1, "points": 10 }] }
        ],
        "scale": { "label": "百分制", "aggregate": { "kind": "sum" } }
    }))
    .unwrap();
    let exam = exams
        .save_outline(&SaveExamOutlineRequest {
            exam_id: exam.summary.id,
            outline,
        })
        .await
        .unwrap();
    // 直接写进题目（相当于出好了题）
    let mut tx = pool.begin().await.unwrap();
    let select = exam.sections[0].groups[0].group.id.unwrap();
    let write = exam.sections[1].groups[0].group.id.unwrap();
    let item = |stem: &str, correct: usize| ItemDraft {
        content: ItemContent::Select {
            stem: stem.into(),
            options: vec![],
        },
        answer: ItemAnswer::Select {
            correct: vec![correct],
        },
        explanation: Some("原文第一句".into()),
        source: Default::default(),
    };
    crate::repositories::exam_repository::ExamRepository::replace_items_conn(
        &mut tx,
        select,
        &[item("A", 0), item("B", 1)],
    )
    .await
    .unwrap();
    crate::repositories::exam_repository::ExamRepository::replace_items_conn(
        &mut tx,
        write,
        &[ItemDraft {
            content: ItemContent::Write {
                prompt: "Write about your city.".into(),
                reference: Some("My city is ...".into()),
            },
            answer: ItemAnswer::Write {},
            explanation: None,
            source: Default::default(),
        }],
    )
    .await
    .unwrap();
    for g in [select, write] {
        crate::repositories::exam_repository::ExamRepository::set_group_status_conn(
            &mut tx, g, "ready", None,
        )
        .await
        .unwrap();
    }
    crate::repositories::exam_repository::ExamRepository::refresh_status_conn(
        &mut tx,
        exam.summary.id,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    exams.get(exam.summary.id).await.unwrap()
}

fn item_ids(exam: &ExamDetail) -> (Id, Id, Id) {
    let s = &exam.sections[0].groups[0].items;
    (s[0].id, s[1].id, exam.sections[1].groups[0].items[0].id)
}

#[tokio::test]
async fn paper_hides_answers_and_needs_a_ready_exam() {
    let pool = memory_pool().await;
    let exam = ready_exam(&pool).await;
    assert_eq!(exam.summary.status, "ready");
    let svc = ExamAttemptService::new(pool.clone(), test_logger());
    let paper = svc.paper(exam.summary.id).await.unwrap();
    assert_eq!(paper.sections.len(), 2);
    assert_eq!(paper.sections[0].score, 4.0);
    // 写作的参考范文不给作答页
    assert_eq!(
        paper.sections[1].groups[0].items[0].content,
        ItemContent::Write {
            prompt: "Write about your city.".into(),
            reference: None
        }
    );
    let text = serde_json::to_string(&paper).unwrap();
    assert!(
        !text.contains("correct") && !text.contains("原文第一句"),
        "{text}"
    );

    // 改题让一组不合格不会发生；把一组清空模拟还没出题：不能考
    let exams = ExamService::new(pool.clone(), test_logger());
    let mut outline = crate::services::exam::outline_of(&exam.sections, exam.scale.clone());
    outline.sections[0].groups[0].count = 3;
    exams
        .save_outline(&SaveExamOutlineRequest {
            exam_id: exam.summary.id,
            outline,
        })
        .await
        .unwrap();
    assert!(svc.paper(exam.summary.id).await.is_err());
}

#[tokio::test]
async fn resume_keeps_answers_and_time_then_submit_grades_objective_items() {
    let pool = memory_pool().await;
    let exam = ready_exam(&pool).await;
    let (a, b, w) = item_ids(&exam);
    let svc = ExamAttemptService::new(pool.clone(), test_logger());
    let attempt = svc.start(exam.summary.id, None).await.unwrap();
    let section = exam.sections[0].id;
    svc.save(&SaveExamResponsesRequest {
        attempt_id: attempt.brief.id,
        responses: vec![
            ResponseInput {
                item_id: a,
                response: Some(ItemResponse::Select { chosen: vec![0] }),
            },
            ResponseInput {
                item_id: b,
                response: Some(ItemResponse::Select { chosen: vec![0] }),
            },
        ],
        section_elapsed: [(section.to_string(), 125_000)].into_iter().collect(),
        current_section: Some(section),
    })
    .await
    .unwrap();
    // 原型对不上的作答被拒绝
    assert!(svc
        .save(&SaveExamResponsesRequest {
            attempt_id: attempt.brief.id,
            responses: vec![ResponseInput {
                item_id: w,
                response: Some(ItemResponse::Select { chosen: vec![0] }),
            }],
            section_elapsed: Default::default(),
            current_section: None,
        })
        .await
        .is_err());

    // 退出后再开：还是这一次，答案与用时都在，交卷前不给分数与答案
    let again = svc.start(exam.summary.id, None).await.unwrap();
    assert_eq!(again.brief.id, attempt.brief.id);
    assert_eq!(again.responses.len(), 2);
    assert_eq!(
        again.section_elapsed.get(&section.to_string()),
        Some(&125_000)
    );
    assert_eq!(again.current_section, Some(section));
    assert!(again.answers.is_empty() && again.responses.iter().all(|r| r.score.is_none()));

    // 写作也作答：交卷后客观题出分，写作等评分
    svc.save(&SaveExamResponsesRequest {
        attempt_id: attempt.brief.id,
        responses: vec![ResponseInput {
            item_id: w,
            response: Some(ItemResponse::Write {
                text: "My city is big.".into(),
            }),
        }],
        section_elapsed: Default::default(),
        current_section: None,
    })
    .await
    .unwrap();
    let submitted = svc.submit(attempt.brief.id).await.unwrap();
    assert_eq!(submitted.brief.status, "submitted");
    assert_eq!(submitted.brief.sections[0].raw, 2.0);
    assert_eq!(submitted.brief.sections[0].full, 4.0);
    assert_eq!(submitted.brief.sections[0].converted, Some(30.0));
    assert_eq!(submitted.answers.len(), 3);
    // 交卷后不能再改
    assert!(svc
        .save(&SaveExamResponsesRequest {
            attempt_id: attempt.brief.id,
            responses: vec![],
            section_elapsed: Default::default(),
            current_section: None,
        })
        .await
        .is_err());

    // 评分任务写上写作的分数后出成绩
    let mut tx = pool.begin().await.unwrap();
    ExamAttemptRepository::set_score_conn(&mut tx, attempt.brief.id, w, Some(7.0), 10.0, None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    svc.recompute(attempt.brief.id, true, None).await.unwrap();
    let graded = svc.get(attempt.brief.id).await.unwrap();
    assert_eq!(graded.brief.status, "graded");
    assert_eq!(
        (graded.brief.score, graded.brief.total),
        (Some(9.0), Some(14.0))
    );
    let reported = graded.brief.reported.unwrap();
    assert_eq!(reported.value, 30.0 + 28.0);
    assert_eq!(reported.max, Some(100.0));

    // 再考一次是新的作答，列表按先后对比
    let second = svc.start(exam.summary.id, None).await.unwrap();
    assert_ne!(second.brief.id, attempt.brief.id);
    let list = svc.list(exam.summary.id).await.unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].status, "graded");
    assert_eq!(list[1].status, "in_progress");
    svc.discard(second.brief.id).await.unwrap();
    assert!(svc.discard(attempt.brief.id).await.is_err());
}

#[tokio::test]
async fn submitting_without_subjective_answers_grades_at_once() {
    let pool = memory_pool().await;
    let exam = ready_exam(&pool).await;
    let (a, _, _) = item_ids(&exam);
    let svc = ExamAttemptService::new(pool.clone(), test_logger());
    let attempt = svc.start(exam.summary.id, None).await.unwrap();
    svc.save(&SaveExamResponsesRequest {
        attempt_id: attempt.brief.id,
        responses: vec![ResponseInput {
            item_id: a,
            response: Some(ItemResponse::Select { chosen: vec![0] }),
        }],
        section_elapsed: Default::default(),
        current_section: None,
    })
    .await
    .unwrap();
    let done = svc.submit(attempt.brief.id).await.unwrap();
    assert_eq!(done.brief.status, "graded");
    assert_eq!(done.brief.score, Some(2.0));
    // 考过的题也能改答案：交过的卷按新答案重算，成绩报告与卷面一致；改回来分数也回来
    let exams = ExamService::new(pool.clone(), test_logger());
    let edit = |correct: usize| UpdateExamItemRequest {
        item_id: a,
        item: ItemDraft {
            content: ItemContent::Select {
                stem: "A2".into(),
                options: vec![],
            },
            answer: ItemAnswer::Select {
                correct: vec![correct],
            },
            explanation: None,
            source: Default::default(),
        },
        resolved: false,
        clear_figure: false,
    };
    exams.update_item(&edit(1)).await.unwrap();
    let regraded = svc.get(attempt.brief.id).await.unwrap();
    assert_eq!(regraded.brief.score, Some(0.0));
    assert_eq!(regraded.brief.status, "graded", "重算不改状态");
    exams.update_item(&edit(0)).await.unwrap();
    assert_eq!(
        svc.get(attempt.brief.id).await.unwrap().brief.score,
        Some(2.0)
    );
}

/// 回归（真实使用）：开始考了还没交卷，录入的题就再也改不了答案、不能重录。
/// 没交卷的作答不锁题：交卷时才按当时的答案判分
#[tokio::test]
async fn unfinished_attempts_do_not_lock_the_questions() {
    let pool = memory_pool().await;
    let exam = ready_exam(&pool).await;
    let (a, _, _) = item_ids(&exam);
    let select_group = exam.sections[0].groups[0].group.id.unwrap();
    let svc = ExamAttemptService::new(pool.clone(), test_logger());
    let attempt = svc.start(exam.summary.id, None).await.unwrap();
    svc.save(&SaveExamResponsesRequest {
        attempt_id: attempt.brief.id,
        responses: vec![ResponseInput {
            item_id: a,
            response: Some(ItemResponse::Select { chosen: vec![1] }),
        }],
        section_elapsed: Default::default(),
        current_section: None,
    })
    .await
    .unwrap();
    let exams = ExamService::new(pool.clone(), test_logger());
    assert!(exams.ensure_can_regenerate(&[select_group]).await.is_ok());
    assert!(exams.ensure_can_replan(exam.summary.id).await.is_ok());
    exams
        .update_item(&UpdateExamItemRequest {
            item_id: a,
            item: ItemDraft {
                content: ItemContent::Select {
                    stem: "A2".into(),
                    options: vec![],
                },
                answer: ItemAnswer::Select { correct: vec![1] },
                explanation: None,
                source: Default::default(),
            },
            resolved: false,
            clear_figure: false,
        })
        .await
        .unwrap();
    // 交卷按改过的答案判
    assert_eq!(
        svc.submit(attempt.brief.id).await.unwrap().brief.score,
        Some(2.0)
    );
}

/// 回归（走查发现）：重出考过的题组会连带删掉以前的作答，旧成绩的各部分得分变成 0、报告里看不到当时答了什么。
/// 考过的题组不能重出 / 删 / 在大纲里去掉；删掉那次成绩后可以
#[tokio::test]
async fn answered_groups_cannot_be_replaced_until_the_attempt_is_deleted() {
    let pool = memory_pool().await;
    let exam = ready_exam(&pool).await;
    let (a, _, _) = item_ids(&exam);
    let select_group = exam.sections[0].groups[0].group.id.unwrap();
    let write_group = exam.sections[1].groups[0].group.id.unwrap();
    let svc = ExamAttemptService::new(pool.clone(), test_logger());
    let attempt = svc.start(exam.summary.id, None).await.unwrap();
    svc.save(&SaveExamResponsesRequest {
        attempt_id: attempt.brief.id,
        responses: vec![ResponseInput {
            item_id: a,
            response: Some(ItemResponse::Select { chosen: vec![0] }),
        }],
        section_elapsed: Default::default(),
        current_section: None,
    })
    .await
    .unwrap();
    svc.submit(attempt.brief.id).await.unwrap();

    let exams = ExamService::new(pool.clone(), test_logger());
    let refused =
        |r: AppResult<()>| matches!(r, Err(AppError::ValidationError(m)) if m.contains("已经考过"));
    assert!(refused(exams.ensure_can_regenerate(&[select_group]).await));
    assert!(refused(exams.ensure_can_replan(exam.summary.id).await));
    // 没作答过的组照样能重出
    assert!(exams.ensure_can_regenerate(&[write_group]).await.is_ok());
    let mut tx = pool.begin().await.unwrap();
    assert!(refused(
        crate::repositories::exam_repository::ExamRepository::replace_items_conn(
            &mut tx,
            select_group,
            &[]
        )
        .await
    ));
    drop(tx);
    assert!(matches!(
        exams.delete_group(select_group).await,
        Err(AppError::ValidationError(_))
    ));
    // 旧成绩的各部分得分仍是当时的
    let list = svc.list(exam.summary.id).await.unwrap();
    assert_eq!(list[0].sections[0].raw, 2.0);

    svc.delete(attempt.brief.id).await.unwrap();
    assert!(exams.ensure_can_regenerate(&[select_group]).await.is_ok());
    assert!(exams.ensure_can_replan(exam.summary.id).await.is_ok());
}

#[tokio::test]
async fn plan_exam_completes_on_grading_and_blocks_deleting_the_exam() {
    let pool = memory_pool().await;
    let fx = seed_schedule(&pool, 1).await;
    // 计划进行中，单词都已掌握：只差模拟考试
    sqlx::query("UPDATE study_plans SET unified_status = 'Active', status = 'normal' WHERE id = ?")
        .bind(fx.plan_id)
        .execute(pool.as_ref())
        .await
        .unwrap();
    sqlx::query("UPDATE study_plan_words SET srs_box = 5 WHERE plan_id = ?")
        .bind(fx.plan_id)
        .execute(pool.as_ref())
        .await
        .unwrap();
    sqlx::query("UPDATE study_plan_schedules SET status = 'completed' WHERE plan_id = ?")
        .bind(fx.plan_id)
        .execute(pool.as_ref())
        .await
        .unwrap();
    let exam = ready_exam(&pool).await;
    let plans = PlanExamService::new(pool.clone(), test_logger());
    let today = crate::time::format_date(crate::time::local_today());
    let tasks = plans
        .add(&AddExamToPlanRequest {
            plan_id: fx.plan_id,
            exam_id: exam.summary.id,
            scheduled_date: today.clone(),
        })
        .await
        .unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].status, "due");
    assert_eq!(plans.today().await.unwrap().len(), 1);
    assert!(plans
        .add(&AddExamToPlanRequest {
            plan_id: fx.plan_id,
            exam_id: exam.summary.id,
            scheduled_date: "2000-01-01".into(),
        })
        .await
        .is_err());

    // 计划用着时不能删试卷
    let exams = ExamService::new(pool.clone(), test_logger());
    let err = exams.delete(exam.summary.id).await.unwrap_err();
    assert!(err.to_string().contains("计划"), "{err}");

    // 计划内考完（没有主观题作答 → 当场出成绩）：任务完成，计划自动完成
    let svc = ExamAttemptService::new(pool.clone(), test_logger());
    let attempt = svc.start(exam.summary.id, Some(fx.plan_id)).await.unwrap();
    assert_eq!(attempt.brief.plan_id, Some(fx.plan_id));
    svc.submit(attempt.brief.id).await.unwrap();
    let tasks = plans.of_plan(fx.plan_id).await.unwrap();
    assert_eq!(tasks[0].status, "completed");
    assert_eq!(tasks[0].attempt_id, Some(attempt.brief.id));
    let status: String = sqlx::query_scalar("SELECT unified_status FROM study_plans WHERE id = ?")
        .bind(fx.plan_id)
        .fetch_one(pool.as_ref())
        .await
        .unwrap();
    assert_eq!(status, "Completed");
    // 学习活动里有这次模拟考试
    let n: i64 = sqlx::query_scalar(&format!(
        "WITH {} SELECT COUNT(*) FROM activity WHERE kind = 'exam'",
        crate::repositories::practice_metrics::ACTIVITY_CTE
    ))
    .fetch_one(pool.as_ref())
    .await
    .unwrap();
    assert_eq!(n, 1);
    // 不在计划里的试卷不能按计划考
    let other = ready_exam(&pool).await;
    assert!(svc.start(other.summary.id, Some(fx.plan_id)).await.is_err());
}
