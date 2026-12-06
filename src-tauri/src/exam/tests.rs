use super::grade::{
    blank_follows_question, fill_needs_judgment, grade_item, normalize_answer, rubric_points,
};
use super::legacy::{from_question_set, MappedGroup};
use super::scale::{convert_section, report, SectionRaw};
use super::validate::{blank_markers, validate_items, validate_outline};
use crate::types::exam::*;
use crate::types::passage::PassageQuestion;
use serde_json::json;

// ---------- JSON 形状（模型与前端按这个交换） ----------

fn sample_outline() -> ExamOutline {
    serde_json::from_value(json!({
        "sections": [
            {
                "skill": "listening",
                "title": "Listening Part 1",
                "timeLimitSec": 1800,
                "conversion": { "kind": "table", "steps": [
                    { "min": 0.9, "value": 8.0 },
                    { "min": 0.6, "value": 6.5 },
                    { "min": 0.0, "value": 4.0 }
                ] },
                "groups": [{
                    "typeName": "Form Completion",
                    "instructions": "Write NO MORE THAN TWO WORDS for each answer.",
                    "params": { "prototype": "fill", "layout": "Name: [[1]]\n\nDate: [[2]]", "maxWords": 2 },
                    "count": 2,
                    "points": 1,
                    "material": { "source": "new_passage", "brief": "A phone call booking a hotel room" },
                    "plays": 1
                }]
            },
            {
                "skill": "reading",
                "title": "Reading Passage 1",
                "conversion": { "kind": "linear", "max": 9 },
                "groups": [
                    {
                        "typeName": "True / False / Not Given",
                        "params": { "prototype": "select", "options": ["True", "False", "Not Given"] },
                        "count": 3,
                        "points": 1,
                        "material": { "source": "passage", "passageId": 7 }
                    },
                    {
                        "typeName": "Matching Headings",
                        "params": { "prototype": "match", "bank": [
                            { "key": "i", "text": "A rising cost" },
                            { "key": "ii", "text": "An unexpected ally" },
                            { "key": "iii", "text": "Looking ahead" }
                        ] },
                        "count": 2,
                        "points": 1,
                        "material": { "source": "passage", "passageId": 7 }
                    }
                ]
            },
            {
                "skill": "writing",
                "title": "Writing Task 2",
                "conversion": { "kind": "linear", "max": 9 },
                "groups": [{
                    "typeName": "Opinion essay",
                    "params": { "prototype": "write", "minWords": 250, "rubric": { "criteria": [
                        { "name": "Task Response", "max": 9 },
                        { "name": "Lexical Resource", "max": 9 }
                    ] } },
                    "count": 1,
                    "points": 9
                }]
            },
            {
                "skill": "speaking",
                "title": "Speaking Part 2",
                "conversion": { "kind": "linear", "max": 9 },
                "groups": [{
                    "typeName": "Long turn",
                    "params": { "prototype": "speak", "mode": "respond", "prepSec": 60, "speakSec": 120,
                        "rubric": { "criteria": [{ "name": "Fluency", "max": 9 }] } },
                    "count": 1,
                    "points": 9
                }]
            }
        ],
        "scale": { "label": "雅思总分", "aggregate": { "kind": "average", "roundTo": 0.5 } }
    }))
    .expect("模型按约定交的大纲能解析")
}

#[test]
fn outline_json_from_model_parses_and_is_valid() {
    let outline = sample_outline();
    assert_eq!(validate_outline(&outline), Vec::<String>::new());
    let group = &outline.sections[0].groups[0];
    assert_eq!(group.params.prototype(), Prototype::Fill);
    assert_eq!(
        group.material,
        GroupMaterial::NewPassage {
            brief: "A phone call booking a hotel room".into(),
            key: None,
        }
    );
    // 没写 material 的默认不要材料
    assert_eq!(outline.sections[2].groups[0].material, GroupMaterial::None);
}

#[test]
fn item_json_shapes_round_trip() {
    let answer: ItemAnswer = serde_json::from_value(json!({ "prototype": "write" })).unwrap();
    assert_eq!(answer, ItemAnswer::Write {});
    let response = ItemResponse::Speak {
        file: Some("3.wav".into()),
        transcript: None,
    };
    let v = serde_json::to_value(&response).unwrap();
    assert_eq!(
        v,
        json!({ "prototype": "speak", "file": "3.wav", "transcript": null })
    );
    let draft: ItemDraft = serde_json::from_value(json!({
        "content": { "prototype": "fill", "blank": 1 },
        "answer": { "prototype": "fill", "accepted": ["Smith"] }
    }))
    .unwrap();
    assert_eq!(
        draft.content,
        ItemContent::Fill {
            blank: 1,
            text: None
        }
    );
    assert_eq!(
        serde_json::to_value(GroupParams::Order { partial: true }).unwrap(),
        json!({ "prototype": "order", "partial": true })
    );
}

// ---------- 大纲校验 ----------

fn problems_after(edit: impl FnOnce(&mut ExamOutline)) -> Vec<String> {
    let mut outline = sample_outline();
    edit(&mut outline);
    validate_outline(&outline)
}

fn has(problems: &[String], needle: &str) -> bool {
    problems.iter().any(|p| p.contains(needle))
}

#[test]
fn outline_problems_name_where_and_what() {
    let p = problems_after(|o| o.sections[0].groups[0].material = GroupMaterial::None);
    assert!(
        has(
            &p,
            "第 1 部分「Listening Part 1」第 1 组「Form Completion」"
        ),
        "{p:?}"
    );
    assert!(has(&p, "听力题组要有材料"), "{p:?}");

    let p = problems_after(|o| o.sections[1].groups[0].plays = Some(2));
    assert!(has(&p, "播放次数只用于听力部分"), "{p:?}");

    // 口头作答放进阅读部分
    let p = problems_after(|o| {
        let speak = o.sections[3].groups[0].clone();
        o.sections[1].groups.push(speak);
    });
    assert!(has(&p, "口头作答只能放在口语部分"), "{p:?}");

    // 版式里的空位与题量对不上
    let p = problems_after(|o| o.sections[0].groups[0].count = 3);
    assert!(has(&p, "[[1]] 到 [[3]]"), "{p:?}");

    // 匹配不能重复用时条目比选项多
    let p = problems_after(|o| o.sections[1].groups[1].count = 4);
    assert!(has(&p, "条目不能比选项多"), "{p:?}");

    let p = problems_after(|o| {
        o.sections[0].conversion = Some(SectionConversion::Table {
            steps: vec![
                ScaleStep {
                    min: 0.5,
                    value: 6.0,
                },
                ScaleStep {
                    min: 0.8,
                    value: 7.0,
                },
            ],
        })
    });
    assert!(has(&p, "从高到低"), "{p:?}");
    assert!(has(&p, "最后一档的得分率要是 0"), "{p:?}");

    let p = problems_after(|o| o.sections[2].conversion = None);
    assert!(has(&p, "取平均时每个部分都要有换算"), "{p:?}");

    let p = problems_after(|o| {
        o.sections[3].groups[0].params = GroupParams::Speak {
            mode: SpeakMode::Respond,
            rubric: None,
            prep_sec: None,
            speak_sec: 60,
        }
    });
    assert!(has(&p, "回答题要有评分标准"), "{p:?}");

    let p = problems_after(|o| o.sections.clear());
    assert!(has(&p, "至少要有一个部分"), "{p:?}");
}

#[test]
fn blank_markers_are_read_in_order() {
    assert_eq!(blank_markers("a [[2]] b [[ 1 ]] c [[x]] [[3"), vec![2, 1]);
}

// ---------- 小题校验 ----------

fn group(params: GroupParams, count: u32) -> OutlineGroup {
    OutlineGroup {
        id: None,
        type_name: "题".into(),
        instructions: String::new(),
        params,
        count,
        points: 1.0,
        material: GroupMaterial::None,
        brief: None,
        plays: None,
        source_set_id: None,
    }
}

fn select_params(options: &[&str], multi: bool) -> GroupParams {
    GroupParams::Select {
        options: options.iter().map(|s| s.to_string()).collect(),
        multi,
        partial: true,
    }
}

fn select_item(stem: &str, options: &[&str], correct: &[usize]) -> ItemDraft {
    ItemDraft {
        content: ItemContent::Select {
            stem: stem.into(),
            options: options.iter().map(|s| s.to_string()).collect(),
        },
        answer: ItemAnswer::Select {
            correct: correct.to_vec(),
        },
        explanation: None,
        source: Default::default(),
    }
}

fn fill_item(blank: u32, text: Option<&str>, accepted: &[&str]) -> ItemDraft {
    ItemDraft {
        content: ItemContent::Fill {
            blank,
            text: text.map(Into::into),
        },
        answer: ItemAnswer::Fill {
            accepted: accepted.iter().map(|s| s.to_string()).collect(),
        },
        explanation: None,
        source: Default::default(),
    }
}

fn match_item(prompt: &str, key: &str) -> ItemDraft {
    ItemDraft {
        content: ItemContent::Match {
            prompt: prompt.into(),
        },
        answer: ItemAnswer::Match { key: key.into() },
        explanation: None,
        source: Default::default(),
    }
}

#[test]
fn select_items_follow_shared_or_own_options() {
    let tfng = group(select_params(&["True", "False", "Not Given"], false), 2);
    let ok = vec![select_item("A", &[], &[2]), select_item("B", &[], &[0])];
    assert!(validate_items(&tfng, &ok).is_empty());

    let bad = vec![
        select_item("A", &["x", "y"], &[0]),
        select_item("B", &[], &[0, 1]),
    ];
    let p = validate_items(&tfng, &bad);
    assert!(has(&p, "第 1 题：这组用共用选项"), "{p:?}");
    assert!(has(&p, "第 2 题：单选题只能有一个正确答案"), "{p:?}");

    let own = group(select_params(&[], true), 1);
    let p = validate_items(&own, &[select_item("Q", &["a", "A", "b"], &[3])]);
    assert!(has(&p, "选项不能为空或重复"), "{p:?}");
    assert!(has(&p, "正确答案不在选项里"), "{p:?}");
}

#[test]
fn count_and_prototype_must_match_the_group() {
    let g = group(select_params(&["Yes", "No"], false), 2);
    let p = validate_items(&g, &[fill_item(1, Some("a [[1]]"), &["x"])]);
    assert!(has(&p, "要 2 道题，实际 1 道"), "{p:?}");
    assert!(has(&p, "要按「选择」出题"), "{p:?}");
}

#[test]
fn match_items_respect_bank_and_reuse() {
    let bank = vec![
        BankOption {
            key: "A".into(),
            text: "one".into(),
        },
        BankOption {
            key: "B".into(),
            text: "two".into(),
        },
        BankOption {
            key: "C".into(),
            text: "three".into(),
        },
    ];
    let g = group(
        GroupParams::Match {
            bank: bank.clone(),
            reuse: false,
        },
        3,
    );
    let p = validate_items(
        &g,
        &[
            match_item("p1", "a"),
            match_item("p2", "A"),
            match_item("p3", "D"),
        ],
    );
    assert!(has(&p, "第 2 题：选项不能重复使用"), "{p:?}");
    assert!(has(&p, "第 3 题：答案不在选项池里"), "{p:?}");

    let reuse = group(GroupParams::Match { bank, reuse: true }, 2);
    assert!(validate_items(&reuse, &[match_item("p1", "A"), match_item("p2", "A")]).is_empty());
    let p = validate_items(&reuse, &[match_item("same", "A"), match_item("same", "B")]);
    assert!(has(&p, "匹配的条目重复"), "{p:?}");
}

#[test]
fn fill_items_check_blanks_bank_and_word_limit() {
    let layout = group(
        GroupParams::Fill {
            layout: Some("Name: [[1]] / Day: [[2]]".into()),
            bank: vec![],
            max_words: Some(2),
        },
        2,
    );
    assert!(validate_items(
        &layout,
        &[
            fill_item(1, None, &["John Smith"]),
            fill_item(2, None, &["Monday"])
        ]
    )
    .is_empty());
    let p = validate_items(
        &layout,
        &[
            fill_item(1, None, &["the third of May"]),
            fill_item(1, Some("x [[1]]"), &["a"]),
        ],
    );
    assert!(has(&p, "第 1 题：答案超过了每空 2 个词"), "{p:?}");
    assert!(has(&p, "第 2 题：这组有版式"), "{p:?}");
    assert!(has(&p, "第 2 题：空位编号重复"), "{p:?}");

    let banked = group(
        GroupParams::Fill {
            layout: None,
            bank: vec!["rise".into(), "fall".into(), "stay".into()],
            max_words: None,
        },
        2,
    );
    let p = validate_items(
        &banked,
        &[
            fill_item(1, Some("Prices [[1]] in May."), &["Rise"]),
            fill_item(2, Some("no blank"), &["grow"]),
        ],
    );
    assert!(!has(&p, "第 1 题"), "选词池比较忽略大小写：{p:?}");
    assert!(has(&p, "第 2 题：句子里要正好有一个空位 [[2]]"), "{p:?}");
    assert!(has(&p, "第 2 题：答案要在选词池里"), "{p:?}");
}

#[test]
fn order_items_need_a_real_permutation() {
    let g = group(GroupParams::Order { partial: false }, 2);
    let item = |order: &[usize]| ItemDraft {
        content: ItemContent::Order {
            segments: vec!["a".into(), "b".into(), "c".into()],
        },
        answer: ItemAnswer::Order {
            order: order.to_vec(),
        },
        explanation: None,
        source: Default::default(),
    };
    let p = validate_items(&g, &[item(&[2, 0, 1]), item(&[0, 1, 2])]);
    assert!(!has(&p, "第 1 题"), "{p:?}");
    assert!(has(&p, "第 2 题：显示的顺序不能已经是正确顺序"), "{p:?}");
    let p = validate_items(&g, &[item(&[0, 0, 1]), item(&[1, 0, 2])]);
    assert!(has(&p, "第 1 题：正确顺序要包含每个片段正好一次"), "{p:?}");
}

#[test]
fn read_aloud_needs_text() {
    let g = group(
        GroupParams::Speak {
            mode: SpeakMode::ReadAloud,
            rubric: None,
            prep_sec: None,
            speak_sec: 30,
        },
        1,
    );
    let item = ItemDraft {
        content: ItemContent::Speak {
            prompt: "Read aloud.".into(),
            text: Some("  ".into()),
        },
        answer: ItemAnswer::Speak {},
        explanation: None,
        source: Default::default(),
    };
    assert!(has(&validate_items(&g, &[item]), "朗读题缺少要读的文字"));
}

// ---------- 判分 ----------

#[test]
fn select_grading_single_and_multi() {
    let single = select_params(&[], false);
    let content = ItemContent::Select {
        stem: "q".into(),
        options: vec![],
    };
    let answer = ItemAnswer::Select { correct: vec![1] };
    let r = |chosen: &[usize]| ItemResponse::Select {
        chosen: chosen.to_vec(),
    };
    assert_eq!(
        grade_item(&single, &content, &answer, Some(&r(&[1])), 2.0),
        Some(2.0)
    );
    assert_eq!(
        grade_item(&single, &content, &answer, Some(&r(&[0])), 2.0),
        Some(0.0)
    );
    assert_eq!(grade_item(&single, &content, &answer, None, 2.0), Some(0.0));

    let multi = select_params(&[], true);
    let answer = ItemAnswer::Select {
        correct: vec![0, 2],
    };
    assert_eq!(
        grade_item(&multi, &content, &answer, Some(&r(&[2, 0])), 2.0),
        Some(2.0)
    );
    assert_eq!(
        grade_item(&multi, &content, &answer, Some(&r(&[0])), 2.0),
        Some(1.0)
    );
    // 选错一个抵消选对一个
    assert_eq!(
        grade_item(&multi, &content, &answer, Some(&r(&[0, 1])), 2.0),
        Some(0.0)
    );
    let strict = GroupParams::Select {
        options: vec![],
        multi: true,
        partial: false,
    };
    assert_eq!(
        grade_item(&strict, &content, &answer, Some(&r(&[0])), 2.0),
        Some(0.0)
    );
}

#[test]
fn fill_grading_normalizes_and_enforces_word_limit() {
    assert_eq!(normalize_answer("  The   Station’s.  "), "the station's");
    let params = GroupParams::Fill {
        layout: None,
        bank: vec![],
        max_words: Some(2),
    };
    let content = ItemContent::Fill {
        blank: 1,
        text: Some("[[1]]".into()),
    };
    let answer = ItemAnswer::Fill {
        accepted: vec!["train station".into(), "station".into()],
    };
    let r = |t: &str| ItemResponse::Fill { text: t.into() };
    assert_eq!(
        grade_item(&params, &content, &answer, Some(&r("Train  Station.")), 1.0),
        Some(1.0)
    );
    assert_eq!(
        grade_item(&params, &content, &answer, Some(&r("station")), 1.0),
        Some(1.0)
    );
    assert_eq!(
        grade_item(
            &params,
            &content,
            &answer,
            Some(&r("the train station")),
            1.0
        ),
        Some(0.0)
    );
    assert_eq!(
        grade_item(&params, &content, &answer, Some(&r("   ")), 1.0),
        Some(0.0)
    );
}

/// 回归（2026-12-06）：问答题、长答案按完全一致判，学生用自己的话答永远拿不到分；对不上时要交给 AI 按意思判
#[test]
fn fill_questions_and_long_answers_go_to_judgment_when_not_exact() {
    let open = GroupParams::Fill {
        layout: None,
        bank: vec![],
        max_words: None,
    };
    let question = ItemContent::Fill {
        blank: 1,
        text: Some("What is Mai's shirt made of? [[1]]".into()),
    };
    let short = ItemAnswer::Fill {
        accepted: vec!["cotton".into()],
    };
    let r = |t: &str| ItemResponse::Fill { text: t.into() };
    // 和参考答案一样：直接满分；空着：0 分
    assert_eq!(
        grade_item(&open, &question, &short, Some(&r("Cotton.")), 2.0),
        Some(2.0)
    );
    assert_eq!(
        grade_item(&open, &question, &short, Some(&r(" ")), 2.0),
        Some(0.0)
    );
    // 问答题用自己的话答：交给评分任务
    assert_eq!(
        grade_item(
            &open,
            &question,
            &short,
            Some(&r("It is made of cotton")),
            2.0
        ),
        None
    );
    // 长答案（一句话）：对不上也交给评分任务
    let sentence = ItemContent::Fill {
        blank: 1,
        text: Some("Why did Tom go home early? Because [[1]]".into()),
    };
    let long = ItemAnswer::Fill {
        accepted: vec!["he felt ill".into()],
    };
    assert!(!blank_follows_question(
        "Why did Tom go home early? Because [[1]]",
        1
    ));
    // 录入的版式里常见的问答写法：加粗问句、分值标注、下一行的作答引导语
    for q in [
        "1. **What is Mai's shirt made of?** [[1]]",
        "Where does she live? (2 marks) [[1]]",
        "Where does she live?\nA: [[1]]",
        "Where does she live?\nAnswer: ______ [[1]]",
        "她住在哪里？\n答：[[1]]",
    ] {
        assert!(blank_follows_question(q, 1), "{q}");
    }
    // 不是问句：句中挖空、括号里的提示词
    for q in [
        "She lives in [[1]].",
        "The answer is (in) [[1]]",
        "Is it a cat? Yes, it is a [[1]] (animal)",
        "What a big cat it is! I like [[1]]",
    ] {
        assert!(!blank_follows_question(q, 1), "{q}");
    }
    assert_eq!(
        grade_item(&open, &sentence, &long, Some(&r("he was sick")), 1.0),
        None
    );
    // 版式里的问答：问句后面隔着作答线
    let layout = GroupParams::Fill {
        layout: Some("1. Where does she live?  ____ [[1]]\n2. Her pet is a [[2]].".into()),
        bank: vec![],
        max_words: None,
    };
    let in_layout = |n| ItemContent::Fill {
        blank: n,
        text: None,
    };
    assert!(fill_needs_judgment(&layout, &in_layout(1), &short));
    assert!(!fill_needs_judgment(&layout, &in_layout(2), &short));
    // 普通填空（短答案、不是问句）、选词填空、限 3 词以内：照参考答案判
    let plain = ItemContent::Fill {
        blank: 1,
        text: Some("The shirt is made of [[1]].".into()),
    };
    assert_eq!(
        grade_item(&open, &plain, &short, Some(&r("wool")), 1.0),
        Some(0.0)
    );
    let banked = GroupParams::Fill {
        layout: None,
        bank: vec!["cotton".into(), "wool".into()],
        max_words: None,
    };
    assert_eq!(
        grade_item(&banked, &question, &short, Some(&r("wool")), 1.0),
        Some(0.0)
    );
    let limited = GroupParams::Fill {
        layout: None,
        bank: vec![],
        max_words: Some(3),
    };
    assert_eq!(
        grade_item(&limited, &sentence, &long, Some(&r("he was sick")), 1.0),
        Some(0.0)
    );
}

#[test]
fn match_order_and_subjective_grading() {
    let m = GroupParams::Match {
        bank: vec![],
        reuse: true,
    };
    let c = ItemContent::Match { prompt: "p".into() };
    let a = ItemAnswer::Match { key: "iv".into() };
    assert_eq!(
        grade_item(
            &m,
            &c,
            &a,
            Some(&ItemResponse::Match { key: " IV ".into() }),
            1.0
        ),
        Some(1.0)
    );

    let o = GroupParams::Order { partial: true };
    let c = ItemContent::Order {
        segments: vec!["a".into(), "b".into(), "c".into(), "d".into()],
    };
    let a = ItemAnswer::Order {
        order: vec![1, 0, 3, 2],
    };
    let r = ItemResponse::Order {
        order: vec![1, 0, 2, 3],
    };
    assert_eq!(grade_item(&o, &c, &a, Some(&r), 2.0), Some(1.0));
    let r = ItemResponse::Order { order: vec![1, 0] };
    assert_eq!(grade_item(&o, &c, &a, Some(&r), 2.0), Some(0.0));

    // 作答的原型不对得 0
    let wrong = ItemResponse::Fill { text: "x".into() };
    assert_eq!(grade_item(&o, &c, &a, Some(&wrong), 2.0), Some(0.0));

    let w = GroupParams::Write {
        rubric: Rubric { criteria: vec![] },
        min_words: None,
        max_words: None,
    };
    let c = ItemContent::Write {
        prompt: "p".into(),
        reference: None,
    };
    let r = ItemResponse::Write {
        text: "essay".into(),
    };
    assert_eq!(
        grade_item(&w, &c, &ItemAnswer::Write {}, Some(&r), 9.0),
        None
    );
}

#[test]
fn rubric_points_clamp_each_criterion() {
    let rubric = Rubric {
        criteria: vec![
            Criterion {
                name: "A".into(),
                max: 4.0,
                descriptors: None,
            },
            Criterion {
                name: "B".into(),
                max: 4.0,
                descriptors: None,
            },
        ],
    };
    assert_eq!(rubric_points(&rubric, &[4.0, 2.0], 10.0), 7.5);
    assert_eq!(rubric_points(&rubric, &[9.0, -1.0], 10.0), 5.0);
    assert_eq!(rubric_points(&rubric, &[3.0], 8.0), 3.0);
}

// ---------- 参考分 ----------

#[test]
fn table_conversion_picks_the_band_reached() {
    let table = SectionConversion::Table {
        steps: vec![
            ScaleStep {
                min: 0.975,
                value: 9.0,
            },
            ScaleStep {
                min: 0.75,
                value: 7.0,
            },
            ScaleStep {
                min: 0.0,
                value: 3.0,
            },
        ],
    };
    let s = |raw: f64| SectionRaw {
        raw,
        full: 40.0,
        conversion: Some(&table),
    };
    assert_eq!(convert_section(&s(39.0)), Some(9.0));
    assert_eq!(convert_section(&s(30.0)), Some(7.0));
    assert_eq!(convert_section(&s(29.0)), Some(3.0));
    assert_eq!(
        convert_section(&SectionRaw {
            raw: 3.0,
            full: 4.0,
            conversion: None
        }),
        None
    );
}

#[test]
fn average_rounds_like_band_scores() {
    let linear9 = SectionConversion::Linear { max: 9.0 };
    let scale = ExamScale {
        label: "雅思总分".into(),
        aggregate: ScaleAggregate::Average {
            round_to: Some(0.5),
        },
    };
    // 6.75、6.75、6.75、5.75 → 平均 6.5
    let s = |raw: f64| SectionRaw {
        raw,
        full: 9.0,
        conversion: Some(&linear9),
    };
    let r = report(&scale, &[s(6.75), s(6.75), s(6.75), s(5.75)]);
    assert_eq!(r.value, 6.5);
    assert_eq!(r.max, Some(9.0));
    // 平均 6.25 进到 6.5，6.125 落到 6.0
    assert_eq!(report(&scale, &[s(6.0), s(6.5)]).value, 6.5);
    assert_eq!(report(&scale, &[s(6.0), s(6.25)]).value, 6.0);
}

#[test]
fn sum_and_linear_aggregates() {
    let listening = SectionConversion::Linear { max: 248.5 };
    let reading = SectionConversion::Linear { max: 248.5 };
    let sum = ExamScale {
        label: "四级总分".into(),
        aggregate: ScaleAggregate::Sum,
    };
    let r = report(
        &sum,
        &[
            SectionRaw {
                raw: 20.0,
                full: 25.0,
                conversion: Some(&listening),
            },
            SectionRaw {
                raw: 15.0,
                full: 30.0,
                conversion: Some(&reading),
            },
            SectionRaw {
                raw: 10.0,
                full: 15.0,
                conversion: None,
            },
        ],
    );
    assert_eq!(r.value, round(198.8 + 124.25 + 10.0));
    assert_eq!(r.max, Some(248.5 + 248.5 + 15.0));
    assert_eq!(r.sections, vec![Some(198.8), Some(124.25), None]);

    let pct = ExamScale {
        label: "百分制".into(),
        aggregate: ScaleAggregate::Linear { max: 100.0 },
    };
    let r = report(
        &pct,
        &[
            SectionRaw {
                raw: 30.0,
                full: 40.0,
                conversion: None,
            },
            SectionRaw {
                raw: 15.0,
                full: 20.0,
                conversion: None,
            },
        ],
    );
    assert_eq!(r.value, 75.0);
}

fn round(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

// ---------- 现有题组的映射 ----------

fn q(kind: &str, stem: &str, options: &[&str], answer: Option<&str>) -> PassageQuestion {
    PassageQuestion {
        id: 0,
        kind: kind.into(),
        stem: stem.into(),
        options: options.iter().map(|s| s.to_string()).collect(),
        answer: answer.map(Into::into),
        explanation: None,
        reference_answer: None,
        rubric: vec![],
        sentence_index: None,
        word: None,
        stem_zh: None,
    }
}

fn as_outline_group(m: &MappedGroup) -> OutlineGroup {
    OutlineGroup {
        id: None,
        type_name: m.type_name.clone(),
        instructions: m.instructions.clone(),
        params: m.params.clone(),
        count: m.items.len() as u32,
        points: m.points,
        material: GroupMaterial::None,
        brief: None,
        plays: None,
        source_set_id: None,
    }
}

#[test]
fn every_existing_kind_maps_to_a_valid_group() {
    let sentences = vec![
        "Tom gave up smoking last year.".to_string(),
        "He feels healthy and happy now.".to_string(),
    ];
    let mut cloze1 = q("cloze", "gave up", &[], Some("gave up"));
    cloze1.sentence_index = Some(0);
    let mut cloze2 = q("cloze", "healthy", &[], Some("healthy"));
    cloze2.sentence_index = Some(1);
    let mut cloze3 = q("cloze", "happy", &[], Some("happy"));
    cloze3.sentence_index = Some(1);
    let mut lost = q("cloze", "missing", &[], Some("missing"));
    lost.sentence_index = Some(1);
    let mut open = q("open", "Why did Tom stop?", &[], None);
    open.reference_answer = Some("For his health.".into());
    open.rubric = vec!["提到健康".into()];
    let defs = ["to stop", "well", "glad"];
    let mut m1 = q("word_match", "", &defs, Some("0"));
    m1.word = Some("give up".into());
    let mut m2 = q("word_match", "", &defs, Some("2"));
    m2.word = Some("happy".into());

    let questions = vec![
        cloze1,
        cloze3,
        cloze2,
        lost,
        q("choice", "Who?", &["Tom", "Ann", "Bo"], Some("0")),
        q("choice", "Bad index", &["x", "y"], Some("5")),
        q("true_false", "Tom smokes now.", &[], Some("false")),
        q(
            "word_meaning",
            "healthy",
            &["well", "ill", "old", "new"],
            Some("0"),
        ),
        m1,
        m2,
        open,
    ];
    let groups = from_question_set(&questions, &sentences, &["sad".into()]);
    let names: Vec<&str> = groups.iter().map(|g| g.type_name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "选词填空",
            "单项选择",
            "判断正误",
            "看词选释义",
            "词义配对",
            "简答"
        ]
    );

    for g in &groups {
        let og = as_outline_group(g);
        assert_eq!(
            validate_items(&og, &g.items),
            Vec::<String>::new(),
            "{}",
            g.type_name
        );
    }

    // 选词填空：按句子顺序编号，同一句两个空，找不到的空跳过；选词池含答案与干扰词
    let GroupParams::Fill { layout, bank, .. } = &groups[0].params else {
        panic!("选词填空应是填空原型");
    };
    assert_eq!(
        layout.as_deref(),
        Some("Tom [[1]] smoking last year.\n\nHe feels [[2]] and [[3]] now.")
    );
    assert_eq!(groups[0].items.len(), 3);
    for w in ["gave up", "healthy", "happy", "sad"] {
        assert!(bank.iter().any(|b| b == w), "选词池缺 {w}：{bank:?}");
    }
    // 下标不对的选择题跳过
    assert_eq!(groups[1].items.len(), 1);
    // 判断：False 是第二项
    assert_eq!(
        groups[2].items[0].answer,
        ItemAnswer::Select { correct: vec![1] }
    );
    // 配对：定义列表变选项池，答案换成编号
    assert_eq!(
        groups[4].items[1].answer,
        ItemAnswer::Match { key: "C".into() }
    );
    assert_eq!(
        groups[4].items[0].content,
        ItemContent::Match {
            prompt: "give up".into()
        }
    );
    // 开放题：评分要点成一个维度，满分 4
    let GroupParams::Write { rubric, .. } = &groups[5].params else {
        panic!("开放题应是书面作答");
    };
    assert_eq!(rubric.criteria[0].descriptors.as_deref(), Some("提到健康"));
    assert_eq!(groups[5].points, 4.0);
}

#[test]
fn open_questions_with_different_rubrics_become_separate_groups() {
    let mut a = q("open", "A?", &[], None);
    a.rubric = vec!["要点甲".into()];
    let mut b = q("open", "B?", &[], None);
    b.rubric = vec!["要点乙".into()];
    let groups = from_question_set(&[a, b], &[], &[]);
    assert_eq!(groups.len(), 2);
}

/// 回归（走查发现）：选词填空把整篇文章抄进版式挖空，材料再显示一遍会重复、甚至露出答案
#[test]
fn layout_copying_the_material_is_detected() {
    use super::validate::layout_repeats_material;
    let material: Vec<String> = [
        "Free hours between lectures can feel surprisingly long.",
        "Planning comes first for the strongest students every week.",
        "Attention fades quickly, and a tired brain records very little.",
        "Phones belong in another room, because a silent screen still pulls the eye.",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let cloze = "Free hours between lectures can feel surprisingly long. Planning comes [[1]] for the strongest students. \
                 Attention fades quickly, and a tired brain records very little. Phones belong in another room, because a silent screen still pulls the eye.";
    assert!(layout_repeats_material(cloze, &material));
    // 摘要填空：改写过的笔记，不算照抄
    let summary =
        "Notes: free time is long; plan the [[1]]; keep sessions [[2]]; leave the phone elsewhere.";
    assert!(!layout_repeats_material(summary, &material));
    // 材料本身带空的句子不拿来比；只抄到一句不算
    let one =
        "Free hours between lectures can feel surprisingly long. The rest is rewritten [[1]].";
    assert!(!layout_repeats_material(one, &material));
}

/// 回归（走查发现）：模型听了「别照抄原文」后把整篇改写一遍当选词填空的版式，逐句比对认不出来
#[test]
fn layout_rewriting_the_whole_material_is_detected() {
    use super::validate::layout_repeats_material;
    let material: Vec<String> = [
        "Free hours between lectures can feel surprisingly long.",
        "Some students fill them with short videos; others open a library book at once.",
        "Surveys suggest the gap between these groups rarely comes down to intelligence or money, but to habits that can be learned in half an hour a day.",
        "Planning comes first.",
        "The strongest students ____ the week in advance, giving every task a fixed time slot.",
        "That plan removes the nightly question of what to do next, which is often why studying is postponed.",
        "Second, the length of a session matters more than the number of sessions.",
        "Attention fades quickly, and a tired brain records very little of what it reads.",
        "Phones belong in another room, because a silent screen still pulls the eye.",
        "Finally, progress depends on returning to the same desk at the same time.",
        "No method is perfect, but a written plan, short sessions and regular habits will carry a student through a hard semester.",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let rewrite = "Free hours between classes can feel much longer than they are. Some students fill them with short videos, \
        while others open a library book at once. Surveys show that the difference between these two groups seldom has much to do \
        with intelligence or money; it usually has to do with habits that anyone can learn in half an hour a day. Planning comes first. \
        The strongest students [[1]] the whole week in advance, giving every task a fixed place in the timetable. Such a schedule removes \
        the nightly question of what to do next. Next, the length of one sitting matters more than the number of sittings. Tired attention \
        records very little. Phones should stay in another room, because a silent screen still pulls the eye. Finally, progress depends on \
        coming back to the same desk at the same hour. No method works perfectly, but a written plan, short sessions and steady habits \
        will carry a student through a hard semester.";
    assert!(layout_repeats_material(rewrite, &material));
    let summary = "Summary: good students [[1]] their week, keep each session [[2]] and leave phones in another room.";
    assert!(!layout_repeats_material(summary, &material));
}
