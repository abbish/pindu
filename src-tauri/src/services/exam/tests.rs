use super::*;
use crate::test_support::{memory_pool, test_logger};
use crate::types::exam::{ExamOrigin, Figure, GroupParams, ItemAnswer, ItemContent};
use serde_json::json;

const NOW: &str = "2026-11-27T00:00:00.000Z";

fn service(pool: &Arc<SqlitePool>) -> ExamService {
    ExamService::new(pool.clone(), test_logger())
}

fn direction(style: Option<&str>) -> ExamDirection {
    ExamDirection {
        exam_style: style.map(Into::into),
        skills: vec![Skill::Reading, Skill::Reading, Skill::Writing],
        topic: Some("  城市生活  ".into()),
        ..Default::default()
    }
}

async fn create(svc: &ExamService, style: Option<&str>) -> ExamDetail {
    svc.create(&CreateExamRequest {
        title: None,
        direction: direction(style),
        copy_from_exam_id: None,
    })
    .await
    .unwrap()
}

/// 一篇短文 + 一套阅读题（选词填空 2 空、选择 1、判断 1），返回 (短文, 题组)
async fn seed_set(pool: &Arc<SqlitePool>) -> (Id, Id) {
    let sentences = json!([
        { "en": "Tom gave up smoking last year.", "zh": "汤姆去年戒了烟。" },
        { "en": "He feels healthy now.", "zh": "他现在觉得很健康。" }
    ]);
    let passage: Id = sqlx::query_scalar(
        "INSERT INTO passages (title, sentences, target_words, level, word_count, created_at, updated_at)
         VALUES ('Tom', ?, '[]', 'a2', 10, ?, ?) RETURNING id",
    )
    .bind(sentences.to_string())
    .bind(NOW)
    .bind(NOW)
    .fetch_one(pool.as_ref())
    .await
    .unwrap();
    let set: Id = sqlx::query_scalar(
        "INSERT INTO passage_question_sets (passage_id, name, mode, spec, cloze_distractors, created_at)
         VALUES (?, '第 1 套', 'reading', '{\"cloze\":2,\"choice\":1,\"trueFalse\":1,\"open\":0,\"difficulty\":\"standard\"}', '[\"sad\"]', ?)
         RETURNING id",
    )
    .bind(passage)
    .bind(NOW)
    .fetch_one(pool.as_ref())
    .await
    .unwrap();
    for (i, (kind, stem, options, answer, sentence)) in [
        ("cloze", "gave up", None, "gave up", Some(0)),
        ("cloze", "healthy", None, "healthy", Some(1)),
        ("choice", "Who?", Some(r#"["Tom","Ann","Bo"]"#), "0", None),
        ("true_false", "Tom smokes now.", None, "false", None),
    ]
    .into_iter()
    .enumerate()
    {
        sqlx::query(
            "INSERT INTO passage_questions (set_id, sort_order, kind, stem, options, answer, rubric, sentence_index)
             VALUES (?, ?, ?, ?, ?, ?, '[]', ?)",
        )
        .bind(set)
        .bind(i as i64)
        .bind(kind)
        .bind(stem)
        .bind(options)
        .bind(answer)
        .bind(sentence)
        .execute(pool.as_ref())
        .await
        .unwrap();
    }
    (passage, set)
}

fn writing_section() -> OutlineSection {
    serde_json::from_value(json!({
        "skill": "writing",
        "title": "Writing",
        "timeLimitSec": 1800,
        "groups": [{
            "typeName": "短文写作",
            "params": { "prototype": "write", "rubric": { "criteria": [{ "name": "内容", "max": 5 }] } },
            "count": 1,
            "points": 15,
            "brief": "写一封邀请信"
        }]
    }))
    .unwrap()
}

#[tokio::test]
async fn create_cleans_direction_and_names_after_the_exam_style() {
    let pool = memory_pool().await;
    let svc = service(&pool);
    let exam = create(&svc, Some(" 大学英语四级 ")).await;
    assert_eq!(exam.summary.title, "大学英语四级 模拟卷");
    assert_eq!(exam.summary.status, "draft");
    assert_eq!(exam.direction.skills, vec![Skill::Reading, Skill::Writing]);
    assert_eq!(exam.direction.topic.as_deref(), Some("城市生活"));
    assert!(exam.sections.is_empty());
    assert_eq!(create(&svc, None).await.summary.title, "模拟试卷");

    let err = svc
        .create(&CreateExamRequest {
            title: None,
            direction: ExamDirection::default(),
            copy_from_exam_id: None,
        })
        .await
        .unwrap_err();
    assert!(err.to_string().contains("至少选一项"), "{err}");
}

#[tokio::test]
async fn outline_problems_are_returned_and_nothing_is_written() {
    let pool = memory_pool().await;
    let svc = service(&pool);
    let exam = create(&svc, None).await;
    let mut section = writing_section();
    section.groups[0].count = 0;
    let err = svc
        .save_outline(&SaveExamOutlineRequest {
            exam_id: exam.summary.id,
            outline: ExamOutline {
                sections: vec![section],
                scale: None,
            },
        })
        .await
        .unwrap_err();
    assert!(
        err.to_string()
            .contains("第 1 部分「Writing」第 1 组「短文写作」：题量"),
        "{err}"
    );
    assert!(svc.get(exam.summary.id).await.unwrap().sections.is_empty());

    // 引用不存在的短文
    let mut reading: OutlineSection = serde_json::from_value(json!({
        "skill": "reading", "title": "R",
        "groups": [{ "typeName": "选择", "params": { "prototype": "select" }, "count": 1, "points": 1,
                     "material": { "source": "passage", "passageId": 999 } }]
    }))
    .unwrap();
    reading.groups[0].brief = None;
    let err = svc
        .save_outline(&SaveExamOutlineRequest {
            exam_id: exam.summary.id,
            outline: ExamOutline {
                sections: vec![reading],
                scale: None,
            },
        })
        .await
        .unwrap_err();
    assert!(err.to_string().contains("找不到这些短文：999"), "{err}");
}

#[tokio::test]
async fn copied_question_set_is_a_ready_snapshot_and_outline_edits_keep_or_clear_items() {
    let pool = memory_pool().await;
    let svc = service(&pool);
    let (passage, set) = seed_set(&pool).await;
    let exam = create(&svc, None).await;
    let id = exam.summary.id;

    let exam = svc
        .add_question_set(&AddExamQuestionSetRequest {
            exam_id: id,
            set_id: set,
            section_id: None,
        })
        .await
        .unwrap();
    assert_eq!(exam.sections.len(), 1);
    let section = &exam.sections[0];
    assert_eq!(section.skill, Skill::Reading);
    assert_eq!(section.title, "Tom");
    let names: Vec<&str> = section
        .groups
        .iter()
        .map(|g| g.group.type_name.as_str())
        .collect();
    assert_eq!(names, ["选词填空", "单项选择", "判断正误"]);
    assert!(section.groups.iter().all(|g| g.status == "ready"
        && g.group.source_set_id == Some(set)
        && g.group.material
            == GroupMaterial::Passage {
                passage_id: passage
            }));
    assert_eq!(section.groups[0].items.len(), 2);
    assert_eq!(exam.summary.status, "ready");
    assert_eq!(exam.summary.item_count, 4);
    assert_eq!(exam.summary.total_score, 4.0);

    // 原样保存（带编号）：题目保留；加一个写作部分：新组待出题，试卷回到草稿；考试时长定下了就不跟着部分变
    let time_before = exam.summary.time_limit_sec;
    let mut outline = outline_of(&exam.sections, None);
    outline.sections.push(writing_section());
    let exam = svc
        .save_outline(&SaveExamOutlineRequest {
            exam_id: id,
            outline: outline.clone(),
        })
        .await
        .unwrap();
    assert_eq!(exam.sections[0].groups[0].items.len(), 2);
    assert_eq!(exam.sections[1].groups[0].status, "pending");
    assert_eq!(exam.summary.status, "draft");
    assert_eq!(exam.summary.time_limit_sec, time_before);
    assert_eq!(exam.summary.total_score, 4.0 + 15.0);

    // 改分值不影响题目；选择题改成 2 道：题目对不上，清掉等重出
    let mut outline = outline_of(&exam.sections, None);
    outline.sections[0].groups[0].points = 2.0;
    outline.sections[0].groups[1].count = 2;
    let exam = svc
        .save_outline(&SaveExamOutlineRequest {
            exam_id: id,
            outline,
        })
        .await
        .unwrap();
    let groups = &exam.sections[0].groups;
    assert_eq!(
        (groups[0].status.as_str(), groups[0].items.len()),
        ("ready", 2)
    );
    assert_eq!(
        (groups[1].status.as_str(), groups[1].items.len()),
        ("pending", 0)
    );

    // 去掉阅读部分：连同题目删除
    let mut outline = outline_of(&exam.sections, None);
    outline.sections.remove(0);
    let exam = svc
        .save_outline(&SaveExamOutlineRequest {
            exam_id: id,
            outline,
        })
        .await
        .unwrap();
    assert_eq!(exam.sections.len(), 1);
    let items: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM exam_items")
        .fetch_one(pool.as_ref())
        .await
        .unwrap();
    assert_eq!(items, 0);
}

#[tokio::test]
async fn copy_structure_without_questions() {
    let pool = memory_pool().await;
    let svc = service(&pool);
    let (_, set) = seed_set(&pool).await;
    let source = create(&svc, Some("四级")).await;
    svc.add_question_set(&AddExamQuestionSetRequest {
        exam_id: source.summary.id,
        set_id: set,
        section_id: None,
    })
    .await
    .unwrap();
    let copy = svc
        .create(&CreateExamRequest {
            title: Some("第二套".into()),
            direction: direction(Some("四级")),
            copy_from_exam_id: Some(source.summary.id),
        })
        .await
        .unwrap();
    assert_eq!(copy.summary.title, "第二套");
    assert_eq!(copy.sections.len(), 1);
    assert_eq!(copy.sections[0].groups.len(), 3);
    assert!(copy.sections[0]
        .groups
        .iter()
        .all(|g| g.status == "pending" && g.items.is_empty()));
    assert_eq!(copy.summary.status, "draft");
}

#[tokio::test]
async fn item_edits_must_keep_the_group_valid() {
    let pool = memory_pool().await;
    let svc = service(&pool);
    let (_, set) = seed_set(&pool).await;
    let exam = create(&svc, None).await;
    let exam = svc
        .add_question_set(&AddExamQuestionSetRequest {
            exam_id: exam.summary.id,
            set_id: set,
            section_id: None,
        })
        .await
        .unwrap();
    let choice = &exam.sections[0].groups[1].items[0];
    let edited = ItemDraft {
        content: ItemContent::Select {
            stem: "Who quit smoking?".into(),
            options: vec!["Tom".into(), "Ann".into()],
        },
        answer: ItemAnswer::Select { correct: vec![0] },
        explanation: Some("第一句".into()),
        source: Default::default(),
    };
    let exam = svc
        .update_item(&UpdateExamItemRequest {
            item_id: choice.id,
            item: edited.clone(),
            resolved: false,
            clear_figure: false,
        })
        .await
        .unwrap();
    assert_eq!(exam.sections[0].groups[1].items[0].content, edited.content);

    let bad = ItemDraft {
        answer: ItemAnswer::Select { correct: vec![5] },
        ..edited
    };
    let err = svc
        .update_item(&UpdateExamItemRequest {
            item_id: choice.id,
            item: bad,
            resolved: false,
            clear_figure: false,
        })
        .await
        .unwrap_err();
    assert!(err.to_string().contains("正确答案不在选项里"), "{err}");
}

#[tokio::test]
async fn transcribed_item_source_is_saved_and_kept_on_edit() {
    let pool = memory_pool().await;
    let svc = service(&pool);
    let (_, set) = seed_set(&pool).await;
    let exam = create(&svc, None).await;
    let exam = svc
        .add_question_set(&AddExamQuestionSetRequest {
            exam_id: exam.summary.id,
            set_id: set,
            section_id: None,
        })
        .await
        .unwrap();
    // AI 出的 / 复制来的题：没有原卷信息
    assert_eq!(exam.summary.origin, ExamOrigin::Generated);
    let group = &exam.sections[0].groups[1];
    assert!(group.pages.is_empty() && group.figures.is_empty());
    assert_eq!(group.items[0].source, ItemSource::default());

    // 照原卷录入时写进的原题号、插图、答案来源、待核对
    let figure = Figure {
        page: 2,
        rect: [0.1, 0.2, 0.5, 0.4],
    };
    let drafts: Vec<ItemDraft> = group
        .items
        .iter()
        .enumerate()
        .map(|(i, it)| ItemDraft {
            content: it.content.clone(),
            answer: it.answer.clone(),
            explanation: it.explanation.clone(),
            source: ItemSource {
                label: Some(format!("({})", i + 5)),
                figure: (i == 0).then(|| figure.clone()),
                answer_from: Some(AnswerFrom::Ai),
                doubt: (i == 0).then(|| "选项 B 看不清".to_string()),
            },
        })
        .collect();
    let group_id = group.group.id.unwrap();
    let mut tx = pool.begin().await.unwrap();
    ExamRepository::replace_items_conn(&mut tx, group_id, &drafts)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let exam = svc.get(exam.summary.id).await.unwrap();
    let item = &exam.sections[0].groups[1].items[0];
    assert_eq!(item.source, drafts[0].source);

    // 改题时不传原题号与插图：保留；答案没改：来源不变；待核对不在改题时清
    let same_answer = ItemDraft {
        source: ItemSource::default(),
        ..drafts[0].clone()
    };
    let exam = svc
        .update_item(&UpdateExamItemRequest {
            item_id: item.id,
            item: same_answer,
            resolved: false,
            clear_figure: false,
        })
        .await
        .unwrap();
    let kept = &exam.sections[0].groups[1].items[0].source;
    assert_eq!(kept.label.as_deref(), Some("(5)"));
    assert_eq!(kept.figure, Some(figure));
    assert_eq!(kept.answer_from, Some(AnswerFrom::Ai));
    assert_eq!(kept.doubt.as_deref(), Some("选项 B 看不清"));

    // 改了答案：记为学习者改过；请求里带的 answer_from 不算数（由程序记）
    let ItemContent::Select { options, .. } = &drafts[0].content else {
        panic!("应是选择题");
    };
    let ItemAnswer::Select { correct } = &drafts[0].answer else {
        panic!("应是选择题");
    };
    let other = (0..options.len()).find(|i| !correct.contains(i)).unwrap();
    let changed = ItemDraft {
        answer: ItemAnswer::Select {
            correct: vec![other],
        },
        source: ItemSource {
            answer_from: Some(AnswerFrom::Paper),
            ..ItemSource::default()
        },
        ..drafts[0].clone()
    };
    let exam = svc
        .update_item(&UpdateExamItemRequest {
            item_id: item.id,
            item: changed,
            resolved: false,
            clear_figure: false,
        })
        .await
        .unwrap();
    let edited = &exam.sections[0].groups[1].items[0].source;
    assert_eq!(edited.answer_from, Some(AnswerFrom::User));
    assert_eq!(edited.label.as_deref(), Some("(5)"));

    // 作答页拿得到原题号与插图（不含答案来源与待核对）
    let paper = crate::services::exam_attempt::ExamAttemptService::new(pool.clone(), test_logger())
        .paper(exam.summary.id)
        .await
        .unwrap();
    let paper_item = &paper.sections[0].groups[1].items[0];
    assert_eq!(paper_item.label.as_deref(), Some("(5)"));
    assert_eq!(paper_item.figure.as_ref().map(|f| f.page), Some(2));
}

#[tokio::test]
async fn deleting_the_last_group_removes_its_section() {
    let pool = memory_pool().await;
    let svc = service(&pool);
    let exam = create(&svc, None).await;
    let exam = svc
        .save_outline(&SaveExamOutlineRequest {
            exam_id: exam.summary.id,
            outline: ExamOutline {
                sections: vec![writing_section()],
                scale: None,
            },
        })
        .await
        .unwrap();
    let group = exam.sections[0].groups[0].group.id.unwrap();
    let exam = svc.delete_group(group).await.unwrap();
    assert!(exam.sections.is_empty());
    assert_eq!(exam.summary.status, "draft");
    assert!(svc.delete_group(group).await.is_err());
}

#[tokio::test]
async fn passages_used_by_exams_cannot_be_deleted_and_exam_delete_cleans_tags() {
    let pool = memory_pool().await;
    let svc = service(&pool);
    let (passage, set) = seed_set(&pool).await;
    let exam = create(&svc, None).await;
    let id = exam.summary.id;
    svc.add_question_set(&AddExamQuestionSetRequest {
        exam_id: id,
        set_id: set,
        section_id: None,
    })
    .await
    .unwrap();

    let passages = PassageService::new(pool.clone(), test_logger());
    let err = passages.delete(passage).await.unwrap_err();
    assert!(err.to_string().contains("用在试卷「模拟试卷」里"), "{err}");

    let tags = crate::services::tag::TagService::new(pool.clone());
    let tag = tags.create_tag("考试").await.unwrap();
    tags.set_material_tags(crate::types::material::MaterialKind::Exam, id, &[tag.id])
        .await
        .unwrap();
    assert_eq!(svc.get(id).await.unwrap().summary.tags.len(), 1);
    let usage = tags.get_tags().await.unwrap();
    assert_eq!(usage.iter().find(|t| t.tag.id == tag.id).unwrap().exams, 1);

    svc.delete(id).await.unwrap();
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM material_tags WHERE kind = 'exam'")
        .fetch_one(pool.as_ref())
        .await
        .unwrap();
    assert_eq!(left, 0);
    // 试卷删掉以后短文可以删
    passages.delete(passage).await.unwrap();
}

#[test]
fn every_prototype_example_is_valid() {
    use crate::exam::validate::{validate_items, validate_outline};
    for info in prototypes() {
        let params: GroupParams = serde_json::from_value(info.params_example.clone()).unwrap();
        assert_eq!(params.prototype(), info.prototype);
        let item: ItemDraft = serde_json::from_value(info.item_example.clone()).unwrap();
        let skill = match info.prototype {
            Prototype::Speak => Skill::Speaking,
            _ => Skill::Reading,
        };
        let count = match &params {
            // 示例版式有两空
            GroupParams::Fill {
                layout: Some(_), ..
            } => 2,
            _ => 1,
        };
        let group = OutlineGroup {
            id: None,
            type_name: info.label.clone(),
            instructions: String::new(),
            params,
            count,
            points: 1.0,
            material: GroupMaterial::None,
            brief: None,
            plays: None,
            source_set_id: None,
        };
        let outline = ExamOutline {
            sections: vec![OutlineSection {
                id: None,
                skill,
                title: "S".into(),
                instructions: None,
                time_limit_sec: None,
                conversion: None,
                groups: vec![group.clone()],
            }],
            scale: None,
        };
        assert_eq!(
            validate_outline(&outline),
            Vec::<String>::new(),
            "{}",
            info.label
        );
        let mut items = vec![item.clone()];
        if count == 2 {
            items.push(ItemDraft {
                content: ItemContent::Fill {
                    blank: 2,
                    text: None,
                },
                answer: ItemAnswer::Fill {
                    accepted: vec!["12 May".into()],
                },
                explanation: None,
                source: Default::default(),
            });
        }
        assert_eq!(
            validate_items(&group, &items),
            Vec::<String>::new(),
            "{}",
            info.label
        );
    }
}

/// 迁移 082 在已有标签数据上重建 material_tags：行原样保留，旧触发器照常工作，试卷能打标签
#[tokio::test]
async fn migration_082_keeps_material_tags_and_triggers() {
    use crate::database::MIGRATOR;
    use sqlx::migrate::Migrator;
    use sqlx::sqlite::SqlitePoolOptions;

    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    let before = Migrator {
        migrations: std::borrow::Cow::Owned(
            MIGRATOR
                .iter()
                .filter(|m| m.version < 82)
                .cloned()
                .collect(),
        ),
        ..Migrator::DEFAULT
    };
    before.run(&pool).await.unwrap();
    for sql in [
        "INSERT INTO tags (id, name, created_at) VALUES (500, '迁移测试标签', ?1)",
        "INSERT INTO word_books (id, title, description, created_at, updated_at) VALUES (500, 'b', '', ?1, ?1)",
        "INSERT INTO passages (id, title, sentences, target_words, level, word_count, created_at, updated_at) VALUES (500, 'p', '[]', '[]', 'a1', 0, ?1, ?1)",
        "INSERT INTO material_tags (id, kind, ref_id, tag_id, created_at) VALUES (7, 'word_book', 500, 500, ?1), (8, 'passage', 500, 500, ?1), (9, 'video', 42, 500, ?1)",
    ] {
        sqlx::query(sql).bind(NOW).execute(&pool).await.unwrap();
    }
    MIGRATOR.run(&pool).await.unwrap();

    let rows: Vec<(i64, String, i64)> =
        sqlx::query_as("SELECT id, kind, ref_id FROM material_tags ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        rows,
        vec![
            (7, "word_book".to_string(), 500),
            (8, "passage".to_string(), 500),
            (9, "video".to_string(), 42)
        ]
    );
    // 旧触发器：删短文清掉它的标签
    sqlx::query("DELETE FROM passages WHERE id = 500")
        .execute(&pool)
        .await
        .unwrap();
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM material_tags WHERE kind = 'passage'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
    // 新种类：试卷能打标签，别的种类仍然拒绝
    sqlx::query(
        "INSERT INTO material_tags (kind, ref_id, tag_id, created_at) VALUES ('exam', 1, 500, ?)",
    )
    .bind(NOW)
    .execute(&pool)
    .await
    .unwrap();
    assert!(sqlx::query(
        "INSERT INTO material_tags (kind, ref_id, tag_id, created_at) VALUES ('plan', 1, 500, ?)"
    )
    .bind(NOW)
    .execute(&pool)
    .await
    .is_err());
}
