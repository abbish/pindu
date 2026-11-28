//! 把短文的已有题组复制进试卷：现有 9 种题型对应到作答原型（plan §3.4）。
//! 复制是快照，之后改 / 删题组不影响试卷。连着的同类题成一组；词义配对按共用的定义列表分组。
//! 数据不合格的题（答案下标不对、空位在句子里找不到）跳过，调用方可以对比数量。
use crate::services::passage_rules::{cloze_bank, token_in_sentence};
use crate::types::exam::{
    BankOption, Criterion, GroupParams, ItemAnswer, ItemContent, ItemDraft, Rubric,
};
use crate::types::passage::PassageQuestion;

/// 复制出来的一组题
#[derive(Debug, Clone, PartialEq)]
pub struct MappedGroup {
    pub type_name: String,
    pub instructions: String,
    pub params: GroupParams,
    pub points: f64,
    pub items: Vec<ItemDraft>,
}

/// 开放题沿用现有的 0–4 分
const OPEN_POINTS: f64 = 4.0;

fn option_key(i: usize) -> String {
    ((b'A' + (i % 26) as u8) as char).to_string()
}

fn index_of(answer: Option<&str>, len: usize) -> Option<usize> {
    answer
        .and_then(|a| a.trim().parse::<usize>().ok())
        .filter(|&i| i < len)
}

/// 分组用的键：同键且相邻的题放一组
fn group_key(q: &PassageQuestion) -> String {
    if q.kind == "word_match" {
        format!("word_match:{}", q.options.join("\u{1f}"))
    } else if q.kind == "open" {
        // 开放题的评分要点各不相同：要点相同的才放一组
        format!("open:{}", q.rubric.join("\u{1f}"))
    } else {
        q.kind.clone()
    }
}

/// `sentences`：短文逐句英文（选词填空按 `sentence_index` 找原句）；`distractors`：题组的干扰词
pub fn from_question_set(
    questions: &[PassageQuestion],
    sentences: &[String],
    distractors: &[String],
) -> Vec<MappedGroup> {
    let mut runs: Vec<Vec<&PassageQuestion>> = Vec::new();
    for q in questions {
        match runs.last_mut() {
            Some(run) if group_key(run[0]) == group_key(q) => run.push(q),
            _ => runs.push(vec![q]),
        }
    }
    runs.into_iter()
        .filter_map(|run| map_run(&run, sentences, distractors))
        .filter(|g| !g.items.is_empty())
        .collect()
}

fn map_run(
    run: &[&PassageQuestion],
    sentences: &[String],
    distractors: &[String],
) -> Option<MappedGroup> {
    let kind = run[0].kind.as_str();
    let group = match kind {
        "cloze" => map_cloze(run, sentences, distractors),
        "choice" | "word_meaning" | "word_context" | "word_synonym" | "word_fill" => {
            let items = run
                .iter()
                .filter_map(|q| {
                    let correct = index_of(q.answer.as_deref(), q.options.len())?;
                    Some(ItemDraft {
                        content: ItemContent::Select {
                            stem: q.stem.clone(),
                            options: q.options.clone(),
                        },
                        answer: ItemAnswer::Select {
                            correct: vec![correct],
                        },
                        explanation: q.explanation.clone(),
                        source: Default::default(),
                    })
                })
                .collect();
            let (type_name, instructions) = match kind {
                "choice" => ("单项选择", "选出最合适的一项。"),
                "word_meaning" => ("看词选释义", "选出这个词的意思。"),
                "word_context" => ("语境义", "选出这个词在句子里的意思。"),
                "word_synonym" => ("近义替换", "选出可以替换它、意思不变的一项。"),
                _ => ("选词完成句子", "选出填进句子最合适的词。"),
            };
            MappedGroup {
                type_name: type_name.into(),
                instructions: instructions.into(),
                params: GroupParams::Select {
                    options: Vec::new(),
                    multi: false,
                    partial: false,
                },
                points: 1.0,
                items,
            }
        }
        "true_false" => MappedGroup {
            type_name: "判断正误".into(),
            instructions: "根据原文判断正误。".into(),
            params: GroupParams::Select {
                options: vec!["True".into(), "False".into()],
                multi: false,
                partial: false,
            },
            points: 1.0,
            items: run
                .iter()
                .filter_map(|q| {
                    let correct = match q.answer.as_deref().map(str::trim) {
                        Some(a) if a.eq_ignore_ascii_case("true") => 0,
                        Some(a) if a.eq_ignore_ascii_case("false") => 1,
                        _ => return None,
                    };
                    Some(ItemDraft {
                        content: ItemContent::Select {
                            stem: q.stem.clone(),
                            options: Vec::new(),
                        },
                        answer: ItemAnswer::Select {
                            correct: vec![correct],
                        },
                        explanation: q.explanation.clone(),
                        source: Default::default(),
                    })
                })
                .collect(),
        },
        "word_match" => {
            let options = &run[0].options;
            MappedGroup {
                type_name: "词义配对".into(),
                instructions: "为每个词选出它的意思。".into(),
                params: GroupParams::Match {
                    bank: options
                        .iter()
                        .enumerate()
                        .map(|(i, text)| BankOption {
                            key: option_key(i),
                            text: text.clone(),
                        })
                        .collect(),
                    reuse: false,
                },
                points: 1.0,
                items: run
                    .iter()
                    .filter_map(|q| {
                        let i = index_of(q.answer.as_deref(), options.len())?;
                        Some(ItemDraft {
                            content: ItemContent::Match {
                                prompt: q.word.clone().unwrap_or_else(|| q.stem.clone()),
                            },
                            answer: ItemAnswer::Match { key: option_key(i) },
                            explanation: q.explanation.clone(),
                            source: Default::default(),
                        })
                    })
                    .collect(),
            }
        }
        "open" => {
            let rubric = Rubric {
                criteria: vec![Criterion {
                    name: "内容要点".into(),
                    max: OPEN_POINTS,
                    descriptors: (!run[0].rubric.is_empty()).then(|| run[0].rubric.join("；")),
                }],
            };
            MappedGroup {
                type_name: "简答".into(),
                instructions: "用英语回答问题。".into(),
                params: GroupParams::Write {
                    rubric,
                    min_words: None,
                    max_words: None,
                },
                points: OPEN_POINTS,
                items: run
                    .iter()
                    .map(|q| ItemDraft {
                        content: ItemContent::Write {
                            prompt: q.stem.clone(),
                            reference: q.reference_answer.clone(),
                        },
                        answer: ItemAnswer::Write {},
                        explanation: q.explanation.clone(),
                        source: Default::default(),
                    })
                    .collect(),
            }
        }
        _ => return None,
    };
    Some(group)
}

/// 选词填空：版式是挖了空的原句（按句子顺序），选词池 = 答案 + 干扰词
fn map_cloze(
    run: &[&PassageQuestion],
    sentences: &[String],
    distractors: &[String],
) -> MappedGroup {
    // 能在原句里找到的空：（句子序号, 在句中的字节位置, 原文写法, 题目）
    let mut located: Vec<(usize, usize, String, &PassageQuestion)> = run
        .iter()
        .filter_map(|q| {
            let si = usize::try_from(q.sentence_index?).ok()?;
            let sentence = sentences.get(si)?;
            let word = q.answer.as_deref().unwrap_or(&q.stem);
            let token = token_in_sentence(sentence, word)?;
            let offset = token.as_ptr() as usize - sentence.as_ptr() as usize;
            Some((si, offset, token.to_string(), *q))
        })
        .collect();
    located.sort_by_key(|(si, offset, _, _)| (*si, *offset));
    // 同一句里两个空落在同一处（重复的词）只留第一个
    located.dedup_by_key(|(si, offset, _, _)| (*si, *offset));

    let mut lines: Vec<String> = Vec::new();
    let mut items = Vec::new();
    let mut i = 0;
    while i < located.len() {
        let si = located[i].0;
        let sentence = &sentences[si];
        let mut line = String::new();
        let mut cursor = 0;
        while i < located.len() && located[i].0 == si {
            let (_, offset, token, q) = &located[i];
            if *offset < cursor {
                i += 1;
                continue;
            }
            let n = items.len() as u32 + 1;
            line.push_str(&sentence[cursor..*offset]);
            line.push_str(&format!("[[{n}]]"));
            cursor = offset + token.len();
            items.push(ItemDraft {
                content: ItemContent::Fill {
                    blank: n,
                    text: None,
                },
                answer: ItemAnswer::Fill {
                    accepted: vec![token.clone()],
                },
                explanation: q.explanation.clone(),
                source: Default::default(),
            });
            i += 1;
        }
        line.push_str(&sentence[cursor..]);
        lines.push(line);
    }

    let answers: Vec<String> = items
        .iter()
        .filter_map(|it| match &it.answer {
            ItemAnswer::Fill { accepted } => accepted.first().cloned(),
            _ => None,
        })
        .collect();
    MappedGroup {
        type_name: "选词填空".into(),
        instructions: "从方框里选出合适的词填空。".into(),
        params: GroupParams::Fill {
            layout: Some(lines.join("\n\n")),
            bank: cloze_bank(&answers, distractors, 0),
            max_words: None,
        },
        points: 1.0,
        items,
    }
}
