//! 真实模型照原卷录入一份试卷，打印录到的结构，用来和原卷逐题对照。默认不跑（`--ignored`）。
//! 用开发数据目录里配好的模型与密钥，但只在它的副本上操作：从只读连接 `VACUUM INTO` 到临时目录，原库不写。
//! 需要先 `npm run agent:build`，并设 `REDLARK_AGENT_BIN` 指向编好的 sidecar。
//! 跑法：`REDLARK_DEV_DB=<vocabulary.db> REDLARK_AGENT_BIN=<redlark-agent.exe> REDLARK_EXAM_FILES="<原卷1>;<原卷2>" [REDLARK_EXAM_NOTE=答案在最后一页] cargo test --lib real_transcribe -- --ignored --nocapture`

use super::*;
use crate::test_support::test_logger;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use std::str::FromStr;

#[tokio::test]
#[ignore]
async fn real_transcribe_a_paper() {
    let (Ok(source), Ok(files)) = (
        std::env::var("REDLARK_DEV_DB"),
        std::env::var("REDLARK_EXAM_FILES"),
    ) else {
        eprintln!("没有设 REDLARK_DEV_DB / REDLARK_EXAM_FILES，跳过");
        return;
    };
    let dir = std::env::temp_dir().join(format!("exam-transcribe-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let copy = dir.join("vocabulary.db");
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
    let mut migrator = sqlx::migrate::Migrator {
        migrations: std::borrow::Cow::Owned(crate::database::MIGRATOR.iter().cloned().collect()),
        ..sqlx::migrate::Migrator::DEFAULT
    };
    migrator.set_ignore_missing(true);
    migrator.run(pool.as_ref()).await.unwrap();
    let logger = test_logger();
    let paths = AgentPaths::resolve(&dir).unwrap();

    let files: Vec<String> = files
        .split(';')
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .map(str::to_string)
        .collect();
    let files = exam_source::check_files(&files).unwrap();
    let svc = ExamTranscriptionService::new(pool.clone(), logger.clone());
    let exam = svc.create(None).await.unwrap();
    let started = std::time::Instant::now();
    let result = svc
        .transcribe(
            exam.summary.id,
            &TranscribeInput {
                files,
                title_given: false,
                note: std::env::var("REDLARK_EXAM_NOTE").ok(),
            },
            &paths,
            &dir,
            || false,
            |done, total, stage| println!("[{done}/{total}] {stage}"),
        )
        .await;
    println!(
        "用时 {:.0}s，结果：{result:?}",
        started.elapsed().as_secs_f64()
    );
    let exam = svc.exams().get(exam.summary.id).await.unwrap();
    println!(
        "\n# {}（{} 页，{}）\n录入说明：\n{}\n",
        exam.summary.title,
        exam.source_pages.unwrap_or(0),
        exam.summary.status,
        exam.source_note.as_deref().unwrap_or("（无）")
    );
    for s in &exam.sections {
        println!("## {}（{}）", s.title, s.skill.label());
        if let Some(i) = &s.instructions {
            println!("{i}\n");
        }
        for g in &s.groups {
            println!(
                "### {}（{}，{} 题 × {} 分，第 {:?} 页，{}{}）\n说明：{}\n参数：{}",
                g.group.type_name,
                g.group.params.prototype().as_str(),
                g.group.count,
                g.group.points,
                g.pages,
                g.status,
                g.error
                    .as_deref()
                    .map(|e| format!("：{e}"))
                    .unwrap_or_default(),
                g.group.instructions,
                serde_json::to_string(&g.group.params).unwrap()
            );
            if let GroupMaterial::Passage { passage_id } = &g.group.material {
                if let Some(b) =
                    crate::repositories::exam_attempt_repository::ExamAttemptRepository::new(
                        pool.clone(),
                    )
                    .passage_brief(*passage_id)
                    .await
                    .unwrap()
                {
                    println!("材料《{}》：{}", b.title, b.sentences.join(" "));
                }
            }
            if !g.figures.is_empty() {
                println!("插图：{:?}", g.figures);
            }
            for it in &g.items {
                println!(
                    "- [{}] {} → {} （答案来自 {:?}{}{}）",
                    it.source.label.as_deref().unwrap_or("?"),
                    serde_json::to_string(&it.content).unwrap(),
                    serde_json::to_string(&it.answer).unwrap(),
                    it.source.answer_from,
                    it.source
                        .doubt
                        .as_deref()
                        .map(|d| format!("；待核对：{d}"))
                        .unwrap_or_default(),
                    it.source
                        .figure
                        .as_ref()
                        .map(|f| format!("；插图 第 {} 页 {:?}", f.page, f.rect))
                        .unwrap_or_default(),
                );
            }
            println!();
        }
    }
    println!(
        "原卷页面在：{}",
        exam_source::pages_dir(&dir, exam.summary.id).display()
    );
}
