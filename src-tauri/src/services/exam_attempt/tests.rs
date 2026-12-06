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
pub(crate) async fn ready_exam(pool: &Arc<SqlitePool>) -> ExamDetail {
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

pub(crate) fn item_ids(exam: &ExamDetail) -> (Id, Id, Id) {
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
        listen_plays: Default::default(),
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
            listen_plays: Default::default(),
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
        listen_plays: Default::default(),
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
            listen_plays: Default::default(),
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
        listen_plays: Default::default(),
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
        listen_plays: Default::default(),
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
        listen_plays: Default::default(),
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

/// 交一份只答了第一题（选对，2 分）的卷
async fn submitted_attempt(pool: &Arc<SqlitePool>, exam: &ExamDetail) -> Id {
    let (a, _, _) = item_ids(exam);
    let svc = ExamAttemptService::new(pool.clone(), test_logger());
    let attempt = svc.start(exam.summary.id, None).await.unwrap();
    svc.save(&SaveExamResponsesRequest {
        attempt_id: attempt.brief.id,
        responses: vec![ResponseInput {
            item_id: a,
            response: Some(ItemResponse::Select { chosen: vec![0] }),
        }],
        section_elapsed: Default::default(),
        listen_plays: Default::default(),
        current_section: None,
    })
    .await
    .unwrap();
    svc.submit(attempt.brief.id).await.unwrap();
    attempt.brief.id
}

/// 回归（代码审查）：在大纲里改了保留题组的分值，已交卷的成绩没跟着重算；考过的试卷还能在大纲里新加题组
#[tokio::test]
async fn saving_the_outline_rescores_and_refuses_new_groups_after_an_exam() {
    let pool = memory_pool().await;
    let exam = ready_exam(&pool).await;
    let attempt_id = submitted_attempt(&pool, &exam).await;
    let svc = ExamAttemptService::new(pool.clone(), test_logger());
    assert_eq!(svc.get(attempt_id).await.unwrap().brief.score, Some(2.0));

    let exams = ExamService::new(pool.clone(), test_logger());
    let mut outline = crate::services::exam::outline_of(&exam.sections, exam.scale.clone());
    outline.sections[0].groups[0].points = 5.0;
    let saved = exams
        .save_outline(&SaveExamOutlineRequest {
            exam_id: exam.summary.id,
            outline: outline.clone(),
        })
        .await
        .unwrap();
    assert_eq!(saved.sections[0].groups[0].items.len(), 2, "题目保留");
    let rescored = svc.get(attempt_id).await.unwrap();
    assert_eq!(rescored.brief.score, Some(5.0), "按新分值重算");
    assert_eq!(rescored.brief.total, Some(20.0));

    let mut more = outline.clone();
    let mut extra = more.sections[0].groups[0].clone();
    extra.id = None;
    more.sections[0].groups.push(extra);
    let err = exams
        .save_outline(&SaveExamOutlineRequest {
            exam_id: exam.summary.id,
            outline: more,
        })
        .await
        .unwrap_err();
    assert!(
        matches!(&err, AppError::ValidationError(m) if m.contains("已经考过")),
        "{err}"
    );
    assert_eq!(
        exams.get(exam.summary.id).await.unwrap().sections[0]
            .groups
            .len(),
        1,
        "什么都没改"
    );
}

/// 回归（代码审查）：考试中途题目被换掉，存作答时遇到不在试卷里的题整批报错，之后的作答全都存不上
#[tokio::test]
async fn saving_skips_questions_that_are_no_longer_in_the_exam() {
    let pool = memory_pool().await;
    let exam = ready_exam(&pool).await;
    let (a, b, _) = item_ids(&exam);
    let svc = ExamAttemptService::new(pool.clone(), test_logger());
    let attempt = svc.start(exam.summary.id, None).await.unwrap();
    svc.save(&SaveExamResponsesRequest {
        attempt_id: attempt.brief.id,
        responses: vec![
            ResponseInput {
                item_id: 999_999,
                response: Some(ItemResponse::Select { chosen: vec![0] }),
            },
            ResponseInput {
                item_id: a,
                response: Some(ItemResponse::Select { chosen: vec![0] }),
            },
            ResponseInput {
                item_id: b,
                response: Some(ItemResponse::Select { chosen: vec![1] }),
            },
        ],
        section_elapsed: Default::default(),
        listen_plays: Default::default(),
        current_section: None,
    })
    .await
    .unwrap();
    let saved = svc.get(attempt.brief.id).await.unwrap();
    let ids: Vec<Id> = saved.responses.iter().map(|r| r.item_id).collect();
    assert_eq!(ids, vec![a, b]);
}

/// 回归（代码审查）：同一次作答交两次卷会重复判分、重复开评分任务；没交卷的作答也能重新评分（被标成已出成绩）
#[tokio::test]
async fn an_attempt_is_submitted_only_once_and_regrading_needs_a_submitted_attempt() {
    let pool = memory_pool().await;
    let exam = ready_exam(&pool).await;
    let svc = ExamAttemptService::new(pool.clone(), test_logger());
    let attempt = svc.start(exam.summary.id, None).await.unwrap();
    assert!(matches!(
        svc.ensure_submitted(attempt.brief.id).await,
        Err(AppError::ValidationError(m)) if m.contains("还没交卷")
    ));
    let (first, second) = tokio::join!(
        svc.submit_once(attempt.brief.id),
        svc.submit_once(attempt.brief.id)
    );
    let (first, second) = (first.unwrap(), second.unwrap());
    assert_eq!(
        [first.1, second.1].iter().filter(|n| **n).count(),
        1,
        "只有一次真的交上"
    );
    assert_ne!(first.0.brief.status, "in_progress");
    assert_ne!(second.0.brief.status, "in_progress");
    let (again, newly) = svc.submit_once(attempt.brief.id).await.unwrap();
    assert!(!newly);
    assert_eq!(again.brief.status, "graded", "没有书面作答：交卷就出成绩");
    assert!(svc.ensure_submitted(attempt.brief.id).await.is_ok());
}

/// 听力两组（短文 A 最多播 2 遍、短文 B 不限）+ 阅读一组（短文 C），返回 (试卷, A, B, C)
async fn listening_exam(pool: &Arc<SqlitePool>) -> (ExamDetail, Id, Id, Id) {
    let mut passages = Vec::new();
    for title in ["A", "B", "C"] {
        let id: Id = sqlx::query_scalar(
            "INSERT INTO passages (title, sentences, target_words, level, word_count, created_at, updated_at)
             VALUES (?, '[{\"en\":\"Hi.\",\"zh\":\"你好。\"}]', '[]', 'a2', 1, ?, ?) RETURNING id",
        )
        .bind(title)
        .bind(crate::time::now_utc())
        .bind(crate::time::now_utc())
        .fetch_one(pool.as_ref())
        .await
        .unwrap();
        passages.push(id);
    }
    let (a, b, c) = (passages[0], passages[1], passages[2]);
    let exams = ExamService::new(pool.clone(), test_logger());
    let exam = exams
        .create(&CreateExamRequest {
            title: Some("听力".into()),
            direction: ExamDirection {
                skills: vec![Skill::Listening, Skill::Reading],
                ..Default::default()
            },
            copy_from_exam_id: None,
        })
        .await
        .unwrap();
    let group = |passage: Id, plays: Option<u32>| {
        json!({ "typeName": "选择", "params": { "prototype": "select" }, "count": 1, "points": 1,
                "material": { "source": "passage", "passageId": passage }, "plays": plays })
    };
    let outline: ExamOutline = serde_json::from_value(json!({
        "sections": [
            { "skill": "listening", "title": "Listening",
              "groups": [group(a, Some(2)), group(b, None)] },
            { "skill": "reading", "title": "Reading", "groups": [group(c, None)] }
        ]
    }))
    .unwrap();
    let exam = exams
        .save_outline(&SaveExamOutlineRequest {
            exam_id: exam.summary.id,
            outline,
        })
        .await
        .unwrap();
    (exam, a, b, c)
}

#[tokio::test]
async fn listen_plays_are_saved_with_the_attempt_only_grow_and_respect_the_limit() {
    let pool = memory_pool().await;
    let (exam, a, b, c) = listening_exam(&pool).await;
    let caps = listen_caps(&exam);
    assert_eq!(caps.get(&a), Some(&Some(2)));
    assert_eq!(caps.get(&b), Some(&None));
    assert!(!caps.contains_key(&c), "阅读部分的短文不是听力材料");

    // 题目还没出（试卷不能考），直接建一次作答测保存
    let repo = ExamAttemptRepository::new(pool.clone());
    let attempt_id = repo.insert(exam.summary.id, None).await.unwrap();
    let svc = ExamAttemptService::new(pool.clone(), test_logger());
    let save = |plays: Vec<(Id, u32)>| SaveExamResponsesRequest {
        attempt_id,
        responses: vec![],
        section_elapsed: Default::default(),
        listen_plays: plays.into_iter().collect(),
        current_section: None,
    };
    assert!(svc.get(attempt_id).await.unwrap().listen_plays.is_empty());

    // 不属于这份卷子听力部分的编号（阅读材料、别的短文）不收
    svc.save(&save(vec![(a, 1), (c, 3), (99_999, 1)]))
        .await
        .unwrap();
    let got = svc.get(attempt_id).await.unwrap().listen_plays;
    assert_eq!(got, [(a, 1)].into_iter().collect());

    // 只增不减：报来更少的遍数（另一台电脑、旧页面）不会把已播的退回去
    svc.save(&save(vec![(a, 0), (b, 4)])).await.unwrap();
    let got = svc.get(attempt_id).await.unwrap().listen_plays;
    assert_eq!(got, [(a, 1), (b, 4)].into_iter().collect());

    // 不超过该组的播放上限；不限次数的照存
    svc.save(&save(vec![(a, 7), (b, 5)])).await.unwrap();
    let got = svc.get(attempt_id).await.unwrap().listen_plays;
    assert_eq!(got, [(a, 2), (b, 5)].into_iter().collect());

    // 不带遍数的保存（只存作答与用时）不动已存的遍数
    svc.save(&save(vec![])).await.unwrap();
    let got = svc.get(attempt_id).await.unwrap().listen_plays;
    assert_eq!(got, [(a, 2), (b, 5)].into_iter().collect());
}

#[test]
fn merging_listen_plays_reports_rejected_ids() {
    let caps: HashMap<Id, Option<u32>> = [(1, Some(3)), (2, None)].into_iter().collect();
    let stored: HashMap<Id, u32> = [(1, 2)].into_iter().collect();
    let incoming: HashMap<Id, u32> = [(1, 1), (2, 5_000), (8, 1), (3, 2)].into_iter().collect();
    let (merged, rejected) = merge_listen_plays(&stored, &incoming, &caps);
    assert_eq!(
        merged,
        [(1, 2), (2, MAX_UNLIMITED_PLAYS)].into_iter().collect()
    );
    assert_eq!(rejected, vec![3, 8]);
}

/// AI 老师点评一次模拟考试时给的材料：成绩、各部分得分、逐题的作答与正确答案、没作答的题
#[tokio::test]
async fn exam_review_message_lists_scores_and_each_answer() {
    let pool = memory_pool().await;
    let exam = ready_exam(&pool).await;
    let (a, b, _) = item_ids(&exam);
    let svc = ExamAttemptService::new(pool.clone(), test_logger());
    let attempt = svc.start(exam.summary.id, None).await.unwrap();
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
        section_elapsed: [("1".to_string(), 120_000)].into_iter().collect(),
        listen_plays: Default::default(),
        current_section: None,
    })
    .await
    .unwrap();
    let done = svc.submit(attempt.brief.id).await.unwrap();
    assert_eq!(done.brief.status, "graded");
    let message = crate::agent::exam_tasks::exam_tutor_message(
        &exam,
        &done,
        &Default::default(),
        &[],
        "点评一下我这次的作答",
    );
    assert!(message.contains("成绩：2 / 14 分"), "{message}");
    assert!(message.contains("- Reading（阅读）：2 / 4"), "{message}");
    assert!(message.contains("用时：2 分钟"), "{message}");
    assert!(message.contains("1. A ✓ 2 / 2 分"), "{message}");
    assert!(message.contains("2. B ✗ 0 / 2 分"), "{message}");
    assert!(message.contains("学生选：A True"), "{message}");
    assert!(message.contains("正确答案：B False"), "{message}");
    assert!(
        message.contains("3. 写作：Write about your city. ○"),
        "{message}"
    );
    assert!(message.contains("解析：原文第一句"), "{message}");
    assert!(!message.contains("{{"), "{message}");
}

/// 问答题一组（按意思判，D101）：一道 "Where does she live? [[1]]"，答案 London，每题 2 分；题目出好
async fn question_exam(pool: &Arc<SqlitePool>) -> ExamDetail {
    let exams = ExamService::new(pool.clone(), test_logger());
    let exam = exams
        .create(&CreateExamRequest {
            title: Some("问答".into()),
            direction: ExamDirection {
                skills: vec![Skill::Reading],
                ..Default::default()
            },
            copy_from_exam_id: None,
        })
        .await
        .unwrap();
    let outline: ExamOutline = serde_json::from_value(json!({
        "sections": [{ "skill": "reading", "title": "Reading",
            "groups": [{ "typeName": "问答", "params": { "prototype": "fill" }, "count": 1, "points": 2 }] }]
    }))
    .unwrap();
    let exam = exams
        .save_outline(&SaveExamOutlineRequest {
            exam_id: exam.summary.id,
            outline,
        })
        .await
        .unwrap();
    let group = exam.sections[0].groups[0].group.id.unwrap();
    let mut tx = pool.begin().await.unwrap();
    crate::repositories::exam_repository::ExamRepository::replace_items_conn(
        &mut tx,
        group,
        &[question_item("London")],
    )
    .await
    .unwrap();
    crate::repositories::exam_repository::ExamRepository::set_group_status_conn(
        &mut tx, group, "ready", None,
    )
    .await
    .unwrap();
    crate::repositories::exam_repository::ExamRepository::refresh_status_conn(
        &mut tx,
        exam.summary.id,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    exams.get(exam.summary.id).await.unwrap()
}

fn question_item(answer: &str) -> ItemDraft {
    ItemDraft {
        content: ItemContent::Fill {
            blank: 1,
            text: Some("Where does she live? [[1]]".into()),
        },
        answer: ItemAnswer::Fill {
            accepted: vec![answer.into()],
        },
        explanation: None,
        source: Default::default(),
    }
}

/// 回归（代码审查，D101）：问答题用自己的话答要等评分；AI 判过以后改了参考答案，旧的判分作废、要补评，
/// 不能沿用对着旧答案判的分数
#[tokio::test]
async fn changing_the_answer_of_a_judged_question_clears_the_old_judgment() {
    let pool = memory_pool().await;
    let exam = question_exam(&pool).await;
    let item = exam.sections[0].groups[0].items[0].id;
    let svc = ExamAttemptService::new(pool.clone(), test_logger());
    let attempt = svc.start(exam.summary.id, None).await.unwrap();
    svc.save(&SaveExamResponsesRequest {
        attempt_id: attempt.brief.id,
        responses: vec![ResponseInput {
            item_id: item,
            response: Some(ItemResponse::Fill {
                text: "She lives in London".into(),
            }),
        }],
        section_elapsed: Default::default(),
        listen_plays: Default::default(),
        current_section: None,
    })
    .await
    .unwrap();
    let submitted = svc.submit(attempt.brief.id).await.unwrap();
    assert_eq!(submitted.brief.status, "submitted", "用自己的话答：等评分");
    assert_eq!(
        svc.attempts_awaiting_judgment(exam.summary.id)
            .await
            .unwrap(),
        vec![attempt.brief.id]
    );
    // 相当于 AI 判了满分、出了成绩
    let mut tx = pool.begin().await.unwrap();
    ExamAttemptRepository::set_score_conn(
        &mut tx,
        attempt.brief.id,
        item,
        Some(2.0),
        2.0,
        Some(&crate::types::exam::ResponseFeedback {
            comment: Some("意思对".into()),
            ..Default::default()
        }),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    svc.recompute(attempt.brief.id, true, None).await.unwrap();
    assert!(svc
        .attempts_awaiting_judgment(exam.summary.id)
        .await
        .unwrap()
        .is_empty());

    // 改了参考答案：旧的判分清掉，等补评
    let exams = ExamService::new(pool.clone(), test_logger());
    exams
        .update_item(&UpdateExamItemRequest {
            item_id: item,
            item: question_item("Paris"),
            resolved: false,
            clear_figure: false,
        })
        .await
        .unwrap();
    let after = svc.get(attempt.brief.id).await.unwrap();
    let r = after.responses.iter().find(|r| r.item_id == item).unwrap();
    assert_eq!(r.score, None);
    assert_eq!(r.feedback, None);
    assert_eq!(
        svc.attempts_awaiting_judgment(exam.summary.id)
            .await
            .unwrap(),
        vec![attempt.brief.id]
    );
}
