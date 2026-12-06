//! 真实模型走一遍：规划 → 写材料 → 出题 → 作答 → 写作评分。默认不跑（`--ignored`）。
//! 用开发数据目录里配好的模型与密钥，但只在它的副本上操作：从只读连接 `VACUUM INTO` 到临时目录，原库不写。
//! 需要先 `npm run agent:build`，并设 `REDLARK_AGENT_BIN` 指向编好的 sidecar。
//! 跑法：`REDLARK_DEV_DB=<vocabulary.db> REDLARK_AGENT_BIN=<redlark-agent.exe> REDLARK_EXAM_STYLE=大学英语四级 cargo test --lib real_exam -- --ignored --nocapture`

use crate::agent::AgentPaths;
use crate::services::exam::ExamService;
use crate::services::exam_attempt::ExamAttemptService;
use crate::services::exam_generation::ExamGenerationService;
use crate::services::exam_grading::ExamGradingService;
use crate::test_support::test_logger;
use crate::types::exam::{
    CreateExamRequest, ExamDirection, GroupParams, ItemContent, ItemResponse, ResponseInput,
    SaveExamResponsesRequest, Skill,
};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use std::str::FromStr;
use std::sync::Arc;

#[tokio::test]
#[ignore]
async fn real_exam_plan_generate_and_grade() {
    let Ok(source) = std::env::var("REDLARK_DEV_DB") else {
        eprintln!("没有设 REDLARK_DEV_DB，跳过");
        return;
    };
    let style = std::env::var("REDLARK_EXAM_STYLE").unwrap_or_else(|_| "大学英语四级".to_string());
    let dir = std::env::temp_dir().join(format!("exam-real-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let copy = dir.join("vocabulary.db");

    // 只读打开原库，整库复制到临时目录
    let ro = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::from_str(&format!("sqlite:{source}"))
                .unwrap()
                .read_only(true),
        )
        .await
        .unwrap();
    sqlx::query(&format!(
        "VACUUM INTO '{}'",
        copy.to_string_lossy().replace('\'', "''")
    ))
    .execute(&ro)
    .await
    .unwrap();
    ro.close().await;

    let pool = Arc::new(
        SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                SqliteConnectOptions::from_str(&format!("sqlite:{}", copy.display())).unwrap(),
            )
            .await
            .unwrap(),
    );
    // 开发库可能执行过别的分支的迁移（本分支没有的号）：副本上忽略它们，只补本分支的
    let mut migrator = sqlx::migrate::Migrator {
        migrations: std::borrow::Cow::Owned(crate::database::MIGRATOR.iter().cloned().collect()),
        ..sqlx::migrate::Migrator::DEFAULT
    };
    migrator.set_ignore_missing(true);
    migrator.run(pool.as_ref()).await.unwrap();
    let logger = test_logger();
    let paths = AgentPaths::resolve(&dir).unwrap();

    let exams = ExamService::new(pool.clone(), logger.clone());
    let exam = exams
        .create(&CreateExamRequest {
            title: None,
            direction: ExamDirection {
                exam_style: Some(style.clone()),
                skills: vec![Skill::Reading, Skill::Writing],
                requirements: Some(
                    "缩短版：只要一篇阅读（两组题，共 6 题左右）和一道写作，总时长 40 分钟"
                        .to_string(),
                ),
                ..Default::default()
            },
            copy_from_exam_id: None,
        })
        .await
        .unwrap();
    let id = exam.summary.id;
    let gen = ExamGenerationService::new(pool.clone(), logger.clone());

    let planned = gen.plan(id, None, &paths, || false).await.unwrap();
    println!(
        "===== 它的理解 =====\n{}",
        planned.understanding.clone().unwrap_or_default()
    );
    for s in &planned.sections {
        println!("· {}（{:?}，{:?} 秒）", s.title, s.skill, s.time_limit_sec);
        for g in &s.groups {
            println!(
                "    - {}：{} × {} 分，原型 {}，材料 {:?}",
                g.group.type_name,
                g.group.count,
                g.group.points,
                g.group.params.prototype().as_str(),
                g.group.material
            );
        }
    }
    println!("参考分：{:?}", planned.scale);
    assert!(!planned.sections.is_empty());

    let result = gen
        .generate(
            id,
            &[],
            &paths,
            || false,
            |d, t, s| println!("[{d}/{t}] {s}"),
        )
        .await
        .unwrap();
    println!("出题结果：{result}");
    let exam = exams.get(id).await.unwrap();
    for g in exam.sections.iter().flat_map(|s| &s.groups) {
        println!(
            "· {} → {}（{} 题）{}",
            g.group.type_name,
            g.status,
            g.items.len(),
            g.error.clone().unwrap_or_default()
        );
        if let Some(first) = g.items.first() {
            println!(
                "    第一题：{}",
                serde_json::to_string(&first.content).unwrap()
            );
            println!(
                "    答案：{}",
                serde_json::to_string(&first.answer).unwrap()
            );
        }
    }

    if exam.summary.status != "ready" {
        println!("有题组没出好，不考了");
        return;
    }
    // 作答：客观题都选第一个 / 填 a，写作交一段短文
    let attempts = ExamAttemptService::new(pool.clone(), logger.clone());
    let attempt = attempts.start(id, None).await.unwrap();
    let mut responses = Vec::new();
    for g in exam.sections.iter().flat_map(|s| &s.groups) {
        for item in &g.items {
            let response = match (&g.group.params, &item.content) {
                (GroupParams::Select { .. }, _) => ItemResponse::Select { chosen: vec![0] },
                (GroupParams::Match { bank, .. }, _) => ItemResponse::Match {
                    key: bank.first().map(|b| b.key.clone()).unwrap_or_default(),
                },
                (GroupParams::Fill { .. }, _) => ItemResponse::Fill { text: "a".into() },
                (GroupParams::Order { .. }, ItemContent::Order { segments }) => ItemResponse::Order {
                    order: (0..segments.len()).collect(),
                },
                (GroupParams::Write { .. }, _) => ItemResponse::Write {
                    text: "Nowadays many young people like to study online. I think online study is useful because we can learn at any time. However, some students can not control themself and they play games. So we should make a plan and follow it. In my opinion, online study is good if we use it in right way.".into(),
                },
                _ => continue,
            };
            responses.push(ResponseInput {
                item_id: item.id,
                response: Some(response),
            });
        }
    }
    attempts
        .save(&SaveExamResponsesRequest {
            attempt_id: attempt.brief.id,
            responses,
            section_elapsed: Default::default(),
            listen_plays: Default::default(),
            current_section: None,
        })
        .await
        .unwrap();
    let submitted = attempts.submit(attempt.brief.id).await.unwrap();
    println!(
        "交卷：{}，客观题 {:?}",
        submitted.brief.status, submitted.brief.sections
    );
    if submitted.brief.status == "submitted" {
        ExamGradingService::new(pool.clone(), logger.clone())
            .grade(attempt.brief.id, false, &paths, &dir, || false)
            .await
            .unwrap();
    }
    let graded = attempts.get(attempt.brief.id).await.unwrap();
    println!(
        "成绩：{:?} / {:?}，参考分 {:?}，评分错误 {:?}",
        graded.brief.score, graded.brief.total, graded.brief.reported, graded.grading_error
    );
    for r in graded.responses.iter().filter(|r| r.feedback.is_some()) {
        println!(
            "评语：{}",
            serde_json::to_string_pretty(&r.feedback).unwrap()
        );
    }
    pool.close().await;
    let _ = std::fs::remove_dir_all(&dir);
}
