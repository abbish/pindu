use super::*;
use crate::test_support::{memory_pool, test_logger};
use serde_json::json;

/// 一份小原卷的版面：语言知识（单选 2 题）+ 阅读（同一篇文章两组：判断 2 题、填空 1 题）+ 听力（单选 1 题）
fn layout() -> Value {
    json!({
        "title": "Unit 3 课堂练习",
        "answerPages": [3, 9],
        "skipped": [{ "what": "第 10 题", "why": "要涂色" }],
        "note": "第 2 页右下角有折痕",
        "sections": [
            {
                "skill": "language",
                "title": "Section I Vocabulary | 词汇",
                "instructions": "| 单词 | 释义 |\n|---|---|\n| leather | 皮革 |",
                "handout": true,
                "groups": [{
                    "typeName": "单项选择",
                    "instructions": "Choose the best answer. / 选择最佳答案。",
                    "params": { "prototype": "select" },
                    "count": 2,
                    "points": null,
                    "pages": [1],
                    "labels": "1-2",
                    "material": "none"
                }]
            },
            {
                "skill": "reading",
                "title": "Section II Reading",
                "groups": [
                    {
                        "typeName": "判断正误",
                        "instructions": "Read and write T or F.",
                        "params": { "prototype": "select", "options": ["T", "F"] },
                        "count": 2,
                        "points": 2,
                        "pages": [2],
                        "labels": "3-4",
                        "material": "passage",
                        "materialKey": "lian"
                    },
                    {
                        "typeName": "笔记填空",
                        "instructions": "Complete the notes.",
                        "params": { "prototype": "fill" },
                        "count": 1,
                        "points": 2,
                        "pages": [2, 99],
                        "labels": "5",
                        "material": "passage",
                        "materialKey": "lian"
                    }
                ]
            },
            {
                "skill": "listening",
                "title": "Section III Listening",
                "groups": [{
                    "typeName": "听对话选答案",
                    "instructions": "",
                    "params": { "prototype": "select" },
                    "count": 1,
                    "points": 1,
                    "pages": [2],
                    "material": "script",
                    "scriptPages": [],
                    "plays": 2
                }]
            }
        ]
    })
}

fn parse_layout(v: Value) -> LayoutSubmission {
    serde_json::from_value(v).unwrap()
}

#[test]
fn layout_becomes_an_outline_without_adding_anything() {
    let (outline, infos, notes) = outline_from_layout(&parse_layout(layout()), 3).unwrap();
    assert_eq!(outline.sections.len(), 3, "原卷几部分就几部分");
    let vocab = &outline.sections[0];
    assert_eq!(vocab.skill, Skill::Language);
    // 模型标成讲义的说明（词汇表）不进试卷，录入说明里提一句
    assert_eq!(vocab.instructions, None);
    assert!(notes.iter().any(|n| n == HANDOUT_NOTE));
    assert_eq!(vocab.groups[0].points, 1.0, "没印分值按 1 分");
    assert_eq!(vocab.groups[0].material, GroupMaterial::None);
    // 阅读两组共用一篇文章：材料等照抄时再填
    assert_eq!(infos[1].material_key.as_deref(), Some("lian"));
    assert_eq!(infos[2].pages, vec![2], "原卷没有的页码去掉");
    // 听力先占位，照抄时换成录到的原文
    assert!(matches!(
        &outline.sections[2].groups[0].material,
        GroupMaterial::NewPassage { brief, .. } if brief == SCRIPT_PLACEHOLDER
    ));
    assert_eq!(outline.sections[2].groups[0].plays, Some(2));
    assert!(outline.scale.is_none(), "录入的试卷不做参考分换算");
    assert!(notes.iter().any(|n| n == "第 2 页右下角有折痕"));
    assert!(notes.iter().any(|n| n == "没有录入：第 10 题（要涂色）"));
    assert!(notes.iter().any(|n| n.contains("每题 1 分")));
}

#[test]
fn layout_pages_must_be_on_the_paper() {
    let mut v = layout();
    v["sections"][0]["groups"][0]["pages"] = json!([7]);
    let problems = outline_from_layout(&parse_layout(v), 3).unwrap_err();
    assert!(
        problems
            .iter()
            .any(|p| p.contains("pages 要是原卷的页码（1–3）")),
        "{problems:?}"
    );
}

/// 存好版面的试卷，返回试卷详情
async fn saved_exam(pool: &Arc<SqlitePool>) -> ExamDetail {
    let svc = ExamTranscriptionService::new(pool.clone(), test_logger());
    let exam = svc.create(Some("Unit 3")).await.unwrap();
    assert_eq!(
        exam.summary.origin,
        crate::types::exam::ExamOrigin::Transcribed
    );
    let (outline, _, _) = outline_from_layout(&parse_layout(layout()), 3).unwrap();
    svc.exams()
        .save_outline(&SaveExamOutlineRequest {
            exam_id: exam.summary.id,
            outline,
        })
        .await
        .unwrap()
}

fn choice(label: &str, stem: &str, correct: usize, from: &str) -> Value {
    json!({
        "label": label,
        "content": { "prototype": "select", "stem": stem, "options": ["natural", "nature", "nation"] },
        "answer": { "prototype": "select", "correct": [correct] },
        "answerFrom": from
    })
}

fn vocab_copy(items: Vec<Value>, count_note: Option<&str>) -> Value {
    json!({
        "expected_count": items.len(),
        "countNote": count_note,
        "params": { "prototype": "select" },
        "items": items
    })
}

#[tokio::test]
async fn copied_items_keep_their_labels_answers_and_doubts() {
    let pool = memory_pool().await;
    let exam = saved_exam(&pool).await;
    let (section, group) = (&exam.sections[0], &exam.sections[0].groups[0]);
    let mut first = choice("1", "Leather is a ___ material.", 0, "paper");
    first["doubt"] = json!("选项 C 看不清");
    first["figure"] = json!({ "page": 1, "rect": [0.1, 0.2, 0.4, 0.5] });
    let second = choice("(2)", "Cotton is soft and breathable.", 1, "ai");
    let copied = copied_group(
        vocab_copy(vec![first, second], None),
        section,
        group,
        false,
        None,
        3,
        false,
    )
    .unwrap();
    let s0 = &copied.items[0].source;
    assert_eq!(s0.label.as_deref(), Some("1"));
    assert_eq!(s0.answer_from, Some(AnswerFrom::Paper));
    assert_eq!(s0.doubt.as_deref(), Some("选项 C 看不清"));
    assert_eq!(s0.figure.as_ref().map(|f| f.page), Some(1));
    assert_eq!(copied.items[1].source.answer_from, Some(AnswerFrom::Ai));
    assert_eq!(copied.items[1].source.label.as_deref(), Some("(2)"));
}

#[tokio::test]
async fn a_different_count_needs_an_explanation() {
    let pool = memory_pool().await;
    let exam = saved_exam(&pool).await;
    let (section, group) = (&exam.sections[0], &exam.sections[0].groups[0]);
    let three = || {
        vec![
            choice("1", "Leather is a ___ material.", 0, "ai"),
            choice("2", "Linen shirts are cool.", 0, "ai"),
            choice("3", "Polyester is cheap.", 0, "ai"),
        ]
    };
    // 没说明：交回去重数
    let err = copied_group(
        vocab_copy(three(), None),
        section,
        group,
        false,
        None,
        3,
        false,
    )
    .unwrap_err();
    assert!(
        err.contains("看版面时数到这组有 2 题，你交了 3 题"),
        "{err}"
    );
    // 说明了原卷确实是 3 题：按原卷
    let ok = copied_group(
        vocab_copy(three(), Some("第 3 题印在下一页")),
        section,
        group,
        false,
        None,
        3,
        false,
    )
    .unwrap();
    assert_eq!(ok.items.len(), 3);
    assert!(ok.notes[0].contains("第 3 题印在下一页"), "{:?}", ok.notes);
    // 最后一次还是对不上：收下，并提醒核对
    let last = copied_group(
        vocab_copy(three(), None),
        section,
        group,
        false,
        None,
        3,
        true,
    )
    .unwrap();
    assert!(
        last.notes[0].contains("请对照原卷看有没有漏"),
        "{:?}",
        last.notes
    );
}

#[tokio::test]
async fn text_that_is_not_on_the_page_is_marked_for_checking() {
    let pool = memory_pool().await;
    let exam = saved_exam(&pool).await;
    let (section, group) = (&exam.sections[0], &exam.sections[0].groups[0]);
    let page = tokens(
        "Section I Vocabulary 1. Leather is a ___ material. A. natural B. nature C. nation \
         2. Cotton is soft and breathable. A. natural B. nature C. nation",
    );
    let copied = copied_group(
        vocab_copy(
            vec![
                choice("1", "Leather is a ___ material.", 0, "ai"),
                // 抄错了：原卷是 Cotton is soft and breathable.
                choice("2", "Cotton feels warm and heavy in winter.", 1, "ai"),
            ],
            None,
        ),
        section,
        group,
        false,
        Some(&page),
        3,
        false,
    )
    .unwrap();
    assert_eq!(copied.items[0].source.doubt, None);
    assert_eq!(copied.items[1].source.doubt.as_deref(), Some(TEXT_MISMATCH));
}

/// 回归（真实模型试跑）：第一遍把写作题标成了选择，第二遍为了凑原型编了四个「候选作文」当选项。
/// 现在可以改成合适的原型，但要说明；不说明就交回去
#[tokio::test]
async fn a_wrong_draft_prototype_can_be_changed_with_a_reason() {
    let pool = memory_pool().await;
    let exam = saved_exam(&pool).await;
    let (section, group) = (&exam.sections[0], &exam.sections[0].groups[0]);
    let write = |note: Option<&str>| {
        json!({
            "expected_count": 2,
            "prototypeNote": note,
            "params": { "prototype": "write", "rubric": { "criteria": [{ "name": "内容", "max": 2 }] } },
            "items": [
                { "label": "1", "content": { "prototype": "write", "prompt": "Write about your favourite clothes." }, "answer": { "prototype": "write" }, "answerFrom": "paper" },
                { "label": "2", "content": { "prototype": "write", "prompt": "Write about a material." }, "answer": { "prototype": "write" }, "answerFrom": "paper" }
            ]
        })
    };
    let err = copied_group(write(None), section, group, false, None, 3, false).unwrap_err();
    assert!(err.contains("prototypeNote"), "{err}");
    let ok = copied_group(
        write(Some("原卷是写作题")),
        section,
        group,
        false,
        None,
        3,
        false,
    )
    .unwrap();
    assert!(matches!(ok.params, GroupParams::Write { .. }));
    assert!(
        ok.notes
            .iter()
            .any(|n| n.contains("改按「书面作答」录入：原卷是写作题")),
        "{:?}",
        ok.notes
    );
}

#[test]
fn answer_lines_after_true_false_stems_are_dropped() {
    assert_eq!(
        strip_answer_line("Lian's grandfather makes belts in a factory. ______"),
        "Lian's grandfather makes belts in a factory."
    );
    assert_eq!(strip_answer_line("Linen is warm. (   )"), "Linen is warm.");
    assert_eq!(strip_answer_line("Linen is warm.（ ）"), "Linen is warm.");
    // 句子中间的空是题目本身
    assert_eq!(
        strip_answer_line("My belt is made of ____ ."),
        "My belt is made of ____ ."
    );
    assert_eq!(strip_answer_line("______"), "______");
}

/// 回归（真实模型试跑）：写作题的「答案来自 AI」会让界面显示「答案是 AI 做的」
#[tokio::test]
async fn writing_items_have_no_answer_source_and_tf_answer_lines_are_dropped() {
    let pool = memory_pool().await;
    let exam = saved_exam(&pool).await;
    let reading = &exam.sections[1];
    let tf = json!({
        "expected_count": 2,
        "params": { "prototype": "select", "options": ["T", "F"] },
        "items": [
            { "label": "3", "content": { "prototype": "select", "stem": "Lian likes leather belts. ______" }, "answer": { "prototype": "select", "correct": [0] }, "answerFrom": "paper" },
            { "label": "4", "content": { "prototype": "select", "stem": "Linen is warm." }, "answer": { "prototype": "select", "correct": [1] }, "answerFrom": "paper" }
        ]
    });
    let copied = copied_group(tf, reading, &reading.groups[0], false, None, 3, false).unwrap();
    assert!(
        matches!(&copied.items[0].content, ItemContent::Select { stem, .. } if stem == "Lian likes leather belts.")
    );
    let (section, group) = (&exam.sections[0], &exam.sections[0].groups[0]);
    let write = json!({
        "expected_count": 2,
        "prototypeNote": "原卷是写作题",
        "params": { "prototype": "write", "rubric": { "criteria": [{ "name": "内容", "max": 2 }] } },
        "items": [
            { "label": "1", "content": { "prototype": "write", "prompt": "Write about clothes." }, "answer": { "prototype": "write" }, "answerFrom": "ai" },
            { "label": "2", "content": { "prototype": "write", "prompt": "Write about a material." }, "answer": { "prototype": "write" }, "answerFrom": "paper" }
        ]
    });
    let copied = copied_group(write, section, group, false, None, 3, false).unwrap();
    assert!(copied.items.iter().all(|i| i.source.answer_from.is_none()));
}

#[tokio::test]
async fn invalid_items_go_back_to_the_model() {
    let pool = memory_pool().await;
    let exam = saved_exam(&pool).await;
    let (section, group) = (&exam.sections[0], &exam.sections[0].groups[0]);
    let err = copied_group(
        vocab_copy(
            vec![
                choice("1", "Leather is a ___ material.", 5, "ai"),
                choice("2", "Cotton is soft.", 0, "ai"),
            ],
            None,
        ),
        section,
        group,
        false,
        None,
        3,
        false,
    )
    .unwrap_err();
    assert!(err.contains("正确答案不在选项里"), "{err}");
}

#[tokio::test]
async fn shared_passage_is_saved_once_and_listening_without_script_is_flagged() {
    let pool = memory_pool().await;
    let exam = saved_exam(&pool).await;
    let svc = ExamTranscriptionService::new(pool.clone(), test_logger());
    let reading = &exam.sections[1];
    let info = |key: Option<&str>, material: &str| GroupSourceInfo {
        labels: None,
        pages: vec![2],
        material: material.into(),
        material_key: key.map(Into::into),
        script_pages: Vec::new(),
    };

    // 阅读第一组：连文章一起抄
    let tf = json!({
        "expected_count": 2,
        "params": { "prototype": "select", "options": ["T", "F"] },
        "items": [
            { "label": "3", "content": { "prototype": "select", "stem": "Lian likes leather belts." }, "answer": { "prototype": "select", "correct": [0] }, "answerFrom": "paper" },
            { "label": "4", "content": { "prototype": "select", "stem": "Linen is warm." }, "answer": { "prototype": "select", "correct": [1] }, "answerFrom": "paper" }
        ],
        "material": { "title": "Lian's Belt", "sentences": [
            { "en": "Lian has a leather belt.", "paragraph": true },
            { "en": "Linen is cool in summer." }
        ] }
    });
    let copied = copied_group(tf, reading, &reading.groups[0], true, None, 3, false).unwrap();
    svc.save_group(
        &exam,
        reading,
        &reading.groups[0],
        &info(Some("lian"), "passage"),
        None,
        copied,
    )
    .await
    .unwrap();
    let exam = svc.exams().get(exam.summary.id).await.unwrap();
    let GroupMaterial::Passage { passage_id } = exam.sections[1].groups[0].group.material else {
        panic!("阅读第一组应该挂上录到的文章");
    };
    assert_eq!(exam.sections[1].groups[0].status, "ready");
    assert_eq!(exam.sections[1].groups[0].pages, vec![2]);
    let items = &exam.sections[1].groups[0].items;
    assert_eq!(items[0].source.label.as_deref(), Some("3"));
    assert_eq!(items[0].source.answer_from, Some(AnswerFrom::Paper));

    // 听力：原卷没印原文，题目照样存下，这组标失败
    let listening = &exam.sections[2];
    let q = json!({
        "expected_count": 1,
        "params": { "prototype": "select" },
        "items": [{ "label": "6", "content": { "prototype": "select", "stem": "Where are they?", "options": ["In a shop", "At school"] }, "answer": { "prototype": "select", "correct": [0] }, "answerFrom": "ai" }]
    });
    let copied = copied_group(q, listening, &listening.groups[0], true, None, 3, false).unwrap();
    let notes = svc
        .save_group(
            &exam,
            listening,
            &listening.groups[0],
            &info(None, "script"),
            None,
            copied,
        )
        .await
        .unwrap();
    assert!(
        notes.iter().any(|n| n.contains("没有听力原文")),
        "{notes:?}"
    );
    let exam = svc.exams().get(exam.summary.id).await.unwrap();
    let g = &exam.sections[2].groups[0];
    assert_eq!(g.status, "failed");
    assert!(g.error.as_deref().unwrap().contains("听力的原文"));
    assert_eq!(g.items.len(), 1, "题目已经录好");
    assert_eq!(exam.summary.status, "draft", "有组没录好时不能考");

    // 共用文章的第二组：不再存一篇
    let fill = json!({
        "expected_count": 1,
        "params": { "prototype": "fill", "layout": "Lian's belt is made of [[1]]." },
        "items": [{ "label": "5", "content": { "prototype": "fill", "blank": 1 }, "answer": { "prototype": "fill", "accepted": ["leather"] }, "answerFrom": "paper" }]
    });
    let copied = copied_group(fill, reading, &reading.groups[1], false, None, 3, false).unwrap();
    svc.save_group(
        &exam,
        &exam.sections[1],
        &exam.sections[1].groups[1],
        &info(Some("lian"), "passage"),
        Some(passage_id),
        copied,
    )
    .await
    .unwrap();
    let exam = svc.exams().get(exam.summary.id).await.unwrap();
    assert_eq!(
        exam.sections[1].groups[1].group.material,
        GroupMaterial::Passage { passage_id }
    );
}

#[tokio::test]
async fn a_failed_transcription_leaves_no_empty_exam() {
    let pool = memory_pool().await;
    let svc = ExamTranscriptionService::new(pool.clone(), test_logger());
    let data = std::env::temp_dir().join(format!("pindu-discard-{}", uuid::Uuid::new_v4()));
    // 一组都没录进来：删掉
    let empty = svc.create(None).await.unwrap();
    std::fs::create_dir_all(exam_source::pages_dir(&data, empty.summary.id)).unwrap();
    svc.discard_if_empty(empty.summary.id, &data).await;
    assert!(svc.exams().get(empty.summary.id).await.is_err());
    assert!(!exam_source::source_dir(&data, empty.summary.id).exists());
    // 已经有结构：留着（可以重录没录好的组）
    let kept = saved_exam(&pool).await;
    svc.discard_if_empty(kept.summary.id, &data).await;
    assert!(svc.exams().get(kept.summary.id).await.is_ok());
    std::fs::remove_dir_all(&data).ok();
}

/// 核对：贴上听力原文后这组可以考；确认过的题清掉待核对，AI 给的答案记为确认过
#[tokio::test]
async fn pasting_the_script_and_confirming_items() {
    let pool = memory_pool().await;
    let exam = saved_exam(&pool).await;
    let svc = ExamTranscriptionService::new(pool.clone(), test_logger());
    let listening = &exam.sections[2];
    let q = json!({
        "expected_count": 1,
        "params": { "prototype": "select" },
        "items": [{ "label": "6", "content": { "prototype": "select", "stem": "Where are they?", "options": ["In a shop", "At school"] }, "answer": { "prototype": "select", "correct": [0] }, "answerFrom": "ai", "doubt": "选项 B 看不清" }]
    });
    let copied = copied_group(q, listening, &listening.groups[0], true, None, 3, false).unwrap();
    let info = GroupSourceInfo {
        material: "script".into(),
        ..Default::default()
    };
    svc.save_group(&exam, listening, &listening.groups[0], &info, None, copied)
        .await
        .unwrap();
    let group_id = listening.groups[0].group.id.unwrap();
    let exams = svc.exams();
    let request = |script: &str| crate::types::exam::UpdateExamGroupRequest {
        group_id,
        type_name: "听对话选答案".into(),
        instructions: "Listen and choose.".into(),
        points: 1.0,
        script: Some(script.into()),
        figures: None,
        params: None,
    };
    let err = exams.update_group(&request("Hi.")).await.unwrap_err();
    assert!(err.to_string().contains("至少两句"), "{err}");
    let exam = exams
        .update_group(&request(
            "A: Can I help you?\nB: Yes, I want a scarf. How much is it?",
        ))
        .await
        .unwrap();
    let g = &exam.sections[2].groups[0];
    assert!(matches!(g.group.material, GroupMaterial::Passage { .. }));
    assert_eq!(g.status, "ready");
    assert_eq!(g.group.instructions, "Listen and choose.");

    let item = &g.items[0];
    assert_eq!(item.source.answer_from, Some(AnswerFrom::Ai));
    let exam = exams.resolve_items(&[item.id]).await.unwrap();
    let item = &exam.sections[2].groups[0].items[0];
    assert_eq!(item.source.doubt, None);
    assert_eq!(item.source.answer_from, Some(AnswerFrom::User));
    assert_eq!(item.source.label.as_deref(), Some("6"));

    // 确认过也能接着改题组；改完这组的题仍要合格（题目自带选项时不能再加共用选项），作答方式不能在这里换
    let edit = |params: GroupParams| crate::types::exam::UpdateExamGroupRequest {
        group_id,
        type_name: "听对话选答案".into(),
        instructions: "Listen and choose.".into(),
        points: 1.0,
        script: None,
        figures: None,
        params: Some(params),
    };
    let err = exams
        .update_group(&edit(GroupParams::Select {
            options: vec!["In a shop".into(), "At school".into()],
            multi: false,
            partial: false,
        }))
        .await
        .unwrap_err();
    assert!(err.to_string().contains("共用选项"), "{err}");
    let exam = exams
        .update_group(&edit(GroupParams::Select {
            options: vec![],
            multi: true,
            partial: true,
        }))
        .await
        .unwrap();
    assert!(matches!(
        &exam.sections[2].groups[0].group.params,
        GroupParams::Select { multi: true, .. }
    ));
    let err = exams
        .update_group(&edit(GroupParams::Order { partial: false }))
        .await
        .unwrap_err();
    assert!(err.to_string().contains("作答方式"), "{err}");
}

#[tokio::test]
async fn transcribed_exams_cannot_be_planned_or_generated() {
    let pool = memory_pool().await;
    let exam = saved_exam(&pool).await;
    let err = ExamService::ensure_generated(&exam).unwrap_err();
    assert!(err.to_string().contains("照原卷录入"), "{err}");
}

#[test]
fn repeated_instructions_and_numbers_come_off_the_question_text() {
    let ins = "Choose the best answer. 选择最佳答案。";
    assert_eq!(
        clean_question_text(
            "Choose the best answer. 选择最佳答案。 1. My new belt is made of ______.",
            ins,
            Some("1")
        ),
        "My new belt is made of ______."
    );
    // 只抄了半句说明
    assert_eq!(
        clean_question_text(
            "Choose the best answer. 2. Tea is grown in ___.",
            ins,
            Some("2")
        ),
        "Tea is grown in ___."
    );
    assert_eq!(
        clean_question_text("(3) It is sold here.", ins, Some("3")),
        "It is sold here."
    );
    // 句子开头的数字不是题号
    assert_eq!(
        clean_question_text("3 boys are washing shoes.", ins, Some("3")),
        "3 boys are washing shoes."
    );
    assert_eq!(
        clean_question_text("A. Lisa works hard.", "", Some("A")),
        "Lisa works hard."
    );
    // 回归（代码审查）：字母题号和题干第一个词一样时不删；题号后面是小数时不删；说明后面接着字母时不删
    assert_eq!(
        clean_question_text("A man is reading.", "", Some("A")),
        "A man is reading."
    );
    assert_eq!(
        clean_question_text("1.5 metres is the height.", "", Some("1")),
        "1.5 metres is the height."
    );
    assert_eq!(
        clean_question_text("Q12 Where is the bag?", "", Some("Q12")),
        "Where is the bag?"
    );
    assert_eq!(
        clean_question_text("Readings are fun.", "Read", Some("4")),
        "Readings are fun."
    );
}

#[test]
fn fill_layout_drops_repeated_instructions_and_word_bank() {
    let bank = vec!["made".to_string(), "worn".to_string(), "sold".to_string()];
    let layout =
        "Fill in the blanks.\nmade  worn  sold\n\nShoes are [[1]] in Italy and [[2]] here.";
    assert_eq!(
        clean_layout(layout, "Fill in the blanks.", &bank),
        "Shoes are [[1]] in Italy and [[2]] here."
    );
    // 去掉后没有空了就保留原样
    assert_eq!(clean_layout("made worn sold", "", &bank), "made worn sold");
}

#[test]
fn material_title_drops_the_instructions() {
    let ins = "Read and write T (true) or F (false). 判断正误。";
    assert_eq!(
        clean_material_title(
            "Part C Reading 阅读（Read and write T (true) or F (false). 判断正误。）",
            ins
        ),
        "Part C Reading 阅读"
    );
    assert_eq!(clean_material_title("Lian's Belt", ins), "Lian's Belt");
}

#[test]
fn only_sections_the_model_marked_as_handout_lose_their_instructions() {
    // 回归（代码审查）：以前按格式猜（表格、# 标题、单独一行的加粗标题），会把真正的作答说明当讲义丢掉。
    // 现在只看模型标的 handout：标了才丢，没标（含旧格式）照留
    let with = |instructions: &str, handout: Option<bool>| {
        let mut v = layout();
        v["sections"][0]["instructions"] = json!(instructions);
        match handout {
            Some(h) => v["sections"][0]["handout"] = json!(h),
            None => {
                v["sections"][0].as_object_mut().unwrap().remove("handout");
            }
        }
        outline_from_layout(&parse_layout(v), 3).unwrap()
    };
    let table = "**Part A 课文词汇表**\n\n| 单词 | 释义 |\n| --- | --- |\n| Lian | 莉安 |";
    let (outline, _, notes) = with(table, Some(true));
    assert_eq!(outline.sections[0].instructions, None);
    assert!(notes.iter().any(|n| n == HANDOUT_NOTE));
    // 有表格、标题、加粗标题的正式说明，模型没标讲义就照留
    let formal =
        "## Part A 词汇\n**每小题 1 分，共 10 分**\n| 题号 | 1-5 | 6-10 |\n| --- | --- | --- |";
    for handout in [Some(false), None] {
        let (outline, _, notes) = with(formal, handout);
        assert_eq!(
            outline.sections[0].instructions.as_deref(),
            Some(formal),
            "{handout:?}"
        );
        assert!(!notes.iter().any(|n| n == HANDOUT_NOTE));
    }
}

#[test]
fn answer_lines_keep_only_the_blank() {
    let layout = "Transform: People make this shirt from cotton.\nAnswer / 答案: [[3]]\n\nMake a question: It is made of wool.\n答案：[[4]]";
    assert_eq!(
        clean_layout(layout, "", &[]),
        "Transform: People make this shirt from cotton.\n[[3]]\n\nMake a question: It is made of wool.\n[[4]]"
    );
    assert_eq!(
        clean_question_text(
            "What is Mai's shirt made of?\nAnswer: [[1]]",
            "",
            Some("16")
        ),
        "What is Mai's shirt made of?\n[[1]]"
    );
    // 句子里的 answer 不动
    assert_eq!(
        clean_question_text("Answer the question: [[2]] is right.", "", None),
        "Answer the question: [[2]] is right."
    );
}

#[test]
fn a_fill_item_must_keep_its_question() {
    assert_eq!(splitless_blanks("[[1]]"), "");
    assert_eq!(
        splitless_blanks("What is it made of? [[2]]"),
        "What is it made of? "
    );
    assert_eq!(splitless_blanks("b[[3]] and [[4]]."), "b and .");
}

#[tokio::test]
async fn a_section_title_and_note_can_be_edited() {
    let pool = memory_pool().await;
    let exam = saved_exam(&pool).await;
    let exams = ExamService::new(pool.clone(), test_logger());
    let section_id = exam.sections[0].id;
    let edit = |title: &str, note: Option<&str>| crate::types::exam::UpdateExamSectionRequest {
        section_id,
        title: title.into(),
        instructions: note.map(str::to_string),
    };
    let err = exams.update_section(&edit("  ", None)).await.unwrap_err();
    assert!(err.to_string().contains("标题"), "{err}");
    let after = exams
        .update_section(&edit("Section I 词汇", Some("  ")))
        .await
        .unwrap();
    let s = &after.sections[0];
    assert_eq!(s.title, "Section I 词汇");
    assert_eq!(s.instructions, None, "空说明不显示");
    assert_eq!(s.groups.len(), exam.sections[0].groups.len(), "题组不动");
    let missing = crate::types::exam::UpdateExamSectionRequest {
        section_id: 9999,
        ..edit("x", None)
    };
    assert!(exams.update_section(&missing).await.is_err());
}

/// 考试时长：整张卷子一个；保存大纲时各部分都有限时就照总和定下，学习者可以改，0 是不限时
#[tokio::test]
async fn the_exam_has_one_duration() {
    let pool = memory_pool().await;
    let exam = saved_exam(&pool).await;
    let exams = ExamService::new(pool.clone(), test_logger());
    let info = |seconds: Option<i64>| crate::types::exam::UpdateExamInfoRequest {
        exam_id: exam.summary.id,
        title: exam.summary.title.clone(),
        description: None,
        time_limit_sec: seconds,
    };
    let set = exams.update_info(&info(Some(1500))).await.unwrap();
    assert_eq!(set.summary.time_limit_sec, Some(1500));
    // 不传不改
    let kept = exams.update_info(&info(None)).await.unwrap();
    assert_eq!(kept.summary.time_limit_sec, Some(1500));
    let none = exams.update_info(&info(Some(0))).await.unwrap();
    assert_eq!(none.summary.time_limit_sec, None, "0 是不限时");
    assert!(exams.update_info(&info(Some(25 * 3600))).await.is_err());
    // 各部分都有限时的大纲：照总和定下
    let mut outline = crate::types::exam::ExamOutline {
        sections: none
            .sections
            .iter()
            .map(|s| crate::types::exam::OutlineSection {
                id: Some(s.id),
                skill: s.skill,
                title: s.title.clone(),
                instructions: s.instructions.clone(),
                time_limit_sec: Some(300),
                conversion: None,
                groups: s.groups.iter().map(|g| g.group.clone()).collect(),
            })
            .collect(),
        scale: None,
    };
    // 回归（代码审查）：学习者选了不限时（存 0），重新规划不能悄悄补上时长
    let still_none = exams
        .save_outline(&crate::types::exam::SaveExamOutlineRequest {
            exam_id: exam.summary.id,
            outline: outline.clone(),
        })
        .await
        .unwrap();
    assert_eq!(
        still_none.summary.time_limit_sec, None,
        "选了不限时就一直不限时"
    );
    // 还没定（NULL）：照各部分的总和定下
    sqlx::query("UPDATE exams SET time_limit_sec = NULL WHERE id = ?")
        .bind(exam.summary.id)
        .execute(pool.as_ref())
        .await
        .unwrap();
    let filled = exams
        .save_outline(&crate::types::exam::SaveExamOutlineRequest {
            exam_id: exam.summary.id,
            outline: outline.clone(),
        })
        .await
        .unwrap();
    assert_eq!(
        filled.summary.time_limit_sec,
        Some(300 * outline.sections.len() as i64)
    );
    // 已经定了的不再改
    outline.sections[0].time_limit_sec = Some(60);
    let again = exams
        .save_outline(&crate::types::exam::SaveExamOutlineRequest {
            exam_id: exam.summary.id,
            outline,
        })
        .await
        .unwrap();
    assert_eq!(again.summary.time_limit_sec, filled.summary.time_limit_sec);
}

#[test]
fn a_check_either_confirms_or_hands_back_the_fixed_group() {
    assert!(check_fixes(json!({ "verdict": "ok" })).is_none());
    // 交了 fixed 却没给改好的整组：当作没改
    assert!(check_fixes(json!({ "verdict": "fixed", "fixes": ["x"] })).is_none());
    let (copy, fixes) = check_fixes(json!({
        "verdict": "fixed",
        "fixes": ["第 5 题选项 C 抄成了 natrual，改为 natural", "  "],
        "copy": { "expected_count": 1, "params": { "prototype": "select" }, "items": [] }
    }))
    .unwrap();
    assert_eq!(
        fixes,
        vec!["第 5 题选项 C 抄成了 natrual，改为 natural".to_string()]
    );
    assert_eq!(copy["expected_count"], 1);
}

#[test]
fn placeholder_notes_count_as_none() {
    // 真实试跑：没有部分说明时模型写了字符串 "null"，卷面上显示出「null」
    assert_eq!(clean_note("null"), "");
    assert_eq!(clean_note(" None "), "");
    assert_eq!(clean_note("无"), "");
    assert_eq!(clean_note("Read the text."), "Read the text.");
}
