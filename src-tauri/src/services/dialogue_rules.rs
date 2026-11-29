//! 对话练习工具的校正规则（D92 B2，纯函数）：AI 老师经练习工具交来的判断，按代码记下的事实收下或退回。
//!
//! - 用词评价：只收代码在那一句里确实匹配到的素材里的词（D95 起素材的全部词汇都是练习范围）。
//! - 纠正卡片：针对的是学生真说过的一句；改的那一段必须出自原话（没用上目标词 / 用英语说两类可以针对整句）。
//! - 值得记下的词：不是这份素材词汇里的词，去重，数量有上限。
//! - 收尾总结：AI 写评价与要记住的；「用得好的」只留记录里对得上的，用上 / 没用上的词与句数由代码填。
//!
//! 退回时返回给模型看的原因（`Err(String)`），模型改了再交。

use crate::types::dialogue::{
    DialogueCard, DialogueHighlight, DialogueNewWord, DialogueRemember, DialogueSession,
    DialogueSummary,
};

pub const VERDICTS: [&str; 3] = ["good", "awkward", "wrong"];
pub const CARD_KINDS: [&str; 5] = [
    "missing_word",
    "word_choice",
    "grammar",
    "better",
    "english",
];
/// 一次练习最多几张卡片（宁少勿多）
pub const MAX_CARDS: usize = 12;
/// 最多几个值得记下的词
pub const MAX_NEW_WORDS: usize = 10;
const MAX_NOTE_CHARS: usize = 200;
const MAX_BETTER_CHARS: usize = 300;
const MAX_HIGHLIGHTS: usize = 5;
const MAX_REMEMBER: usize = 4;

fn chars(s: &str) -> usize {
    s.chars().count()
}

/// 比较用：小写、弯引号换直引号、空白归一、去掉首尾标点
fn norm(s: &str) -> String {
    s.replace(['\u{2019}', '\u{2018}'], "'")
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c: char| c.is_ascii_punctuation() && c != '\'')
        .to_string()
}

fn target_of<'a>(session: &'a DialogueSession, word: &str) -> Option<&'a str> {
    let key = word.trim().to_lowercase();
    session
        .targets
        .iter()
        .find(|t| t.word.to_lowercase() == key)
        .map(|t| t.word.as_str())
}

/// 退回时列出素材里的词（很多时只列前 20 个，提示用 search_material 查）
fn listed(session: &DialogueSession) -> String {
    let words: Vec<&str> = session.targets.iter().map(|t| t.word.as_str()).collect();
    if words.len() > 20 {
        format!(
            "{} 等 {} 个，可以用 search_material 查",
            words[..20].join("、"),
            words.len()
        )
    } else {
        words.join("、")
    }
}

fn last_index(session: &DialogueSession) -> i64 {
    session.lines.last().map_or(0, |l| l.index)
}

/// 用词评价：给学生第 `index` 句（空 = 最近用到这个词的一句）里的目标词记下 good / awkward / wrong
pub fn review(
    session: &mut DialogueSession,
    word: &str,
    index: Option<i64>,
    verdict: &str,
    note: &str,
) -> Result<String, String> {
    if !VERDICTS.contains(&verdict) {
        return Err("verdict must be good, awkward or wrong".to_string());
    }
    let Some(target) = target_of(session, word).map(str::to_string) else {
        return Err(format!(
            "「{}」不是这份素材词汇里的词（素材的词：{}）",
            word.trim(),
            listed(session)
        ));
    };
    let found = session
        .uses
        .iter_mut()
        .rfind(|u| u.word == target && index.is_none_or(|i| u.index == i));
    let Some(found) = found else {
        return Err(match index {
            Some(i) => format!(
                "学生第 {i} 句里没有用到 {target}（以练习状态为准：代码按词形和词组匹配，变形也算）"
            ),
            None => format!("学生还没有用到 {target}（以练习状态为准）"),
        });
    };
    found.verdict = Some(verdict.to_string());
    let note: String = note.trim().chars().take(MAX_NOTE_CHARS).collect();
    found.note = (!note.is_empty()).then_some(note);
    Ok(format!(
        "{}（第 {} 句「{}」）：{}",
        target,
        found.index,
        found.form,
        match verdict {
            "good" => "用对了",
            "awkward" => "不太自然",
            _ => "用错了",
        }
    ))
}

/// 纠正卡片的参数
pub struct CardInput<'a> {
    pub kind: &'a str,
    pub index: Option<i64>,
    pub original: &'a str,
    pub better: &'a str,
    pub note: &'a str,
    pub word: Option<&'a str>,
}

/// 留一张纠正卡片
pub fn add_card(
    session: &mut DialogueSession,
    input: &CardInput<'_>,
    at: &str,
) -> Result<DialogueCard, String> {
    if !CARD_KINDS.contains(&input.kind) {
        return Err(format!("kind must be one of {}", CARD_KINDS.join(" / ")));
    }
    if session.cards.len() >= MAX_CARDS {
        return Err(format!(
            "这次已经有 {MAX_CARDS} 张卡片了：只留最重要的，别的在对话里带过"
        ));
    }
    let index = input.index.unwrap_or_else(|| last_index(session));
    let Some(line) = session.lines.iter().find(|l| l.index == index) else {
        return Err(format!(
            "没有学生的第 {index} 句（学生一共说了 {} 句）",
            session.lines.len()
        ));
    };
    let whole_line = matches!(input.kind, "missing_word" | "english");
    let original = match input.original.trim() {
        "" if whole_line => line.text.clone(),
        "" => return Err("original 要写学生原话里有问题的那一段".to_string()),
        text => text.to_string(),
    };
    if !whole_line && !norm(&line.text).contains(&norm(&original)) {
        return Err(format!(
            "「{original}」不在学生第 {index} 句的原话里（原话：{}）。original 要照抄学生说的那一段",
            line.text
        ));
    }
    let better = input.better.trim();
    if better.is_empty() || chars(better) > MAX_BETTER_CHARS {
        return Err(format!(
            "better 要写更好的说法（不超过 {MAX_BETTER_CHARS} 个字）"
        ));
    }
    // missing_word 卡片说的是「该用上哪个目标词」：词要写，而且要是这次的目标词（界面把卡片和词卡对上）
    let word = match input.word.map(str::trim).filter(|w| !w.is_empty()) {
        Some(w) => match target_of(session, w) {
            Some(t) => Some(t.to_string()),
            None if input.kind == "missing_word" => {
                return Err(format!(
                "「{w}」不是这份素材词汇里的词。missing_word 卡片的 word 要写素材里的词之一：{}",
                listed(session)
            ))
            }
            None => None,
        },
        None if input.kind == "missing_word" => {
            return Err("missing_word 卡片要写 word：学生本可以用上的那个素材里的词".to_string())
        }
        None => None,
    };
    if norm(better) == norm(&original) && input.kind != "missing_word" {
        return Err("better 和原话一样：没有要改的就不用留卡片".to_string());
    }
    let card = DialogueCard {
        kind: input.kind.to_string(),
        index,
        original: original.chars().take(MAX_BETTER_CHARS).collect(),
        better: better.to_string(),
        note: input.note.trim().chars().take(MAX_NOTE_CHARS).collect(),
        word,
        at: at.to_string(),
    };
    session.cards.push(card.clone());
    Ok(card)
}

/// 标一个值得记下的词（不是目标词）；同一个词再标一次就更新释义与例句
pub fn note_word(
    session: &mut DialogueSession,
    word: &str,
    meaning: &str,
    example: &str,
) -> Result<DialogueNewWord, String> {
    let word = word.trim();
    let ok = !word.is_empty()
        && chars(word) <= 40
        && word
            .chars()
            .all(|c| c.is_ascii_alphabetic() || " '-".contains(c))
        && word.chars().any(|c| c.is_ascii_alphabetic());
    if !ok {
        return Err("word 要写英文单词或词组的原形".to_string());
    }
    if target_of(session, word).is_some() {
        return Err(format!("{word} 已经是这份素材里的词，不用再记"));
    }
    let meaning = meaning.trim();
    if meaning.is_empty() || chars(meaning) > 40 {
        return Err("meaning 要写简短的中文释义（不超过 40 个字）".to_string());
    }
    let item = DialogueNewWord {
        word: word.to_string(),
        meaning: meaning.to_string(),
        example: example.trim().chars().take(MAX_NOTE_CHARS).collect(),
    };
    if let Some(existing) = session
        .new_words
        .iter_mut()
        .find(|w| w.word.eq_ignore_ascii_case(word))
    {
        *existing = item.clone();
        return Ok(item);
    }
    if session.new_words.len() >= MAX_NEW_WORDS {
        return Err(format!("已经标了 {MAX_NEW_WORDS} 个词了，只留最值得记的"));
    }
    session.new_words.push(item.clone());
    Ok(item)
}

/// 「用得好的」一条：哪个词、哪一句（空 = 这个词评价最好的一次）、好在哪
pub struct HighlightInput<'a> {
    pub word: &'a str,
    pub index: Option<i64>,
    pub note: &'a str,
}

/// 收尾总结：AI 的评价与要记住的 + 代码按记录算的用词
pub fn summarize(
    session: &DialogueSession,
    comment: &str,
    highlights: &[HighlightInput<'_>],
    remember: &[(String, String)],
    next_time: &str,
) -> Result<DialogueSummary, String> {
    let comment = comment.trim();
    if comment.is_empty() || chars(comment) > MAX_NOTE_CHARS {
        return Err(format!(
            "comment 要写一句整体评价（不超过 {MAX_NOTE_CHARS} 个字）"
        ));
    }
    let mut picked: Vec<DialogueHighlight> = Vec::new();
    for h in highlights {
        let Some(target) = target_of(session, h.word) else {
            continue;
        };
        let rank = |v: Option<&str>| match v {
            Some("good") => 0,
            None => 1,
            Some("awkward") => 2,
            _ => 3,
        };
        let found = session
            .uses
            .iter()
            .filter(|u| u.word == target && h.index.is_none_or(|i| u.index == i))
            .filter(|u| u.verdict.as_deref() != Some("wrong"))
            .min_by_key(|u| rank(u.verdict.as_deref()));
        if let Some(u) = found {
            if picked.iter().any(|p| p.word == u.word) {
                continue;
            }
            picked.push(DialogueHighlight {
                word: u.word.clone(),
                index: u.index,
                sentence: u.sentence.clone(),
                note: h.note.trim().chars().take(MAX_NOTE_CHARS).collect(),
            });
        }
    }
    picked.truncate(MAX_HIGHLIGHTS);
    let remember: Vec<DialogueRemember> = remember
        .iter()
        .filter(|(say, _)| !say.trim().is_empty())
        .take(MAX_REMEMBER)
        .map(|(say, note)| DialogueRemember {
            say: say.trim().chars().take(MAX_BETTER_CHARS).collect(),
            note: note.trim().chars().take(MAX_NOTE_CHARS).collect(),
        })
        .collect();
    let used_by = |good_only: bool| -> Vec<String> {
        session
            .targets
            .iter()
            .filter(|t| {
                session.uses.iter().any(|u| {
                    u.word == t.word && (!good_only || u.verdict.as_deref() == Some("good"))
                })
            })
            .map(|t| t.word.clone())
            .collect()
    };
    let used = used_by(false);
    Ok(DialogueSummary {
        comment: comment.to_string(),
        highlights: picked,
        remember,
        next_time: next_time.trim().chars().take(MAX_NOTE_CHARS).collect(),
        used_well: used_by(true),
        // 没用上的只列优先练的（素材里的词可能很多）
        unused: crate::services::dialogue::focus_of(&session.targets)
            .into_iter()
            .filter(|t| !used.contains(&t.word))
            .map(|t| t.word.clone())
            .collect(),
        used,
        sentences: session.sentences,
    })
}

#[cfg(test)]
mod missing_word_tests {
    use super::*;
    use crate::types::dialogue::{DialogueLine, DialogueTarget};

    fn session() -> DialogueSession {
        DialogueSession {
            id: "x".into(),
            kind: "passage".into(),
            ref_id: 1,
            title: "t".into(),
            mode: "auto".into(),
            targets: vec![DialogueTarget {
                word: "reserve".into(),
                meaning: String::new(),
                forms: Vec::new(),
                status: "new".into(),
                example: String::new(),
                focus: false,
            }],
            uses: Vec::new(),
            sentences: 1,
            lines: vec![DialogueLine {
                index: 1,
                text: "I want to book a table.".into(),
                at: "a".into(),
            }],
            cards: Vec::new(),
            new_words: Vec::new(),
            summary: None,
            active_ms: 0,
            status: "active".into(),
            started_at: "a".into(),
            updated_at: "a".into(),
            completed_at: None,
        }
    }

    fn card<'a>(word: Option<&'a str>) -> CardInput<'a> {
        CardInput {
            kind: "missing_word",
            index: Some(1),
            original: "",
            better: "I want to reserve a table.",
            note: "",
            word,
        }
    }

    #[test]
    fn missing_word_card_must_name_a_target_word() {
        let mut s = session();
        let err = add_card(&mut s, &card(None), "t").unwrap_err();
        assert!(err.contains("要写 word"), "{err}");
        let err = add_card(&mut s, &card(Some("book")), "t").unwrap_err();
        assert!(
            err.contains("不是这份素材词汇里的词") && err.contains("reserve"),
            "{err}"
        );
        let ok = add_card(&mut s, &card(Some("Reserve")), "t").unwrap();
        assert_eq!(ok.word.as_deref(), Some("reserve"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::dialogue::{DialogueLine, DialogueTarget};

    fn session() -> DialogueSession {
        let targets: Vec<DialogueTarget> = ["reserve", "menu", "confirm"]
            .iter()
            .map(|w| DialogueTarget {
                word: w.to_string(),
                meaning: String::new(),
                forms: Vec::new(),
                status: "new".into(),
                example: String::new(),
                focus: false,
            })
            .collect();
        let at = "2026-11-28T01:00:00.000Z";
        let said = [
            "I want to book a table.",
            "I reserved a table for two.",
            "Can I see the menu, please?",
        ];
        let mut uses = Vec::new();
        let mut lines = Vec::new();
        for (i, text) in said.iter().enumerate() {
            let index = i as i64 + 1;
            uses.extend(crate::services::dialogue::uses_in(
                text, index, &targets, at,
            ));
            lines.push(DialogueLine {
                index,
                text: text.to_string(),
                at: at.into(),
            });
        }
        DialogueSession {
            id: "d".into(),
            kind: "passage".into(),
            ref_id: 1,
            title: "At the Restaurant".into(),
            mode: "auto".into(),
            targets,
            uses,
            sentences: 3,
            lines,
            cards: Vec::new(),
            new_words: Vec::new(),
            summary: None,
            active_ms: 0,
            status: "active".into(),
            started_at: at.into(),
            updated_at: at.into(),
            completed_at: None,
        }
    }

    #[test]
    fn review_only_accepts_words_the_student_really_used() {
        let mut s = session();
        assert_eq!(
            review(&mut s, "Reserve", None, "good", "过去式用对了").unwrap(),
            "reserve（第 2 句「reserved」）：用对了"
        );
        assert_eq!(s.uses[0].verdict.as_deref(), Some("good"));
        assert_eq!(s.uses[0].note.as_deref(), Some("过去式用对了"));
        // 第 1 句没用 reserve（book a table 不算）；confirm 还没用过；不是目标词的不收；评价只有三种
        assert!(review(&mut s, "reserve", Some(1), "good", "")
            .unwrap_err()
            .contains("第 1 句里没有用到 reserve"));
        assert!(review(&mut s, "confirm", None, "good", "")
            .unwrap_err()
            .contains("还没有用到 confirm"));
        assert!(review(&mut s, "table", None, "good", "")
            .unwrap_err()
            .contains("不是这份素材词汇里的词"));
        assert!(review(&mut s, "menu", None, "great", "").is_err());
    }

    #[test]
    fn cards_must_quote_what_the_student_said() {
        let mut s = session();
        let at = "2026-11-28T01:01:00.000Z";
        let card = add_card(
            &mut s,
            &CardInput {
                kind: "missing_word",
                index: Some(1),
                original: "",
                better: "I'd like to reserve a table.",
                note: "book a table 也对，今天的词是 reserve",
                word: Some("reserve"),
            },
            at,
        )
        .unwrap();
        // 没用上目标词：可以针对整句
        assert_eq!(card.original, "I want to book a table.");
        assert_eq!(card.word.as_deref(), Some("reserve"));
        // 其他种类：改的那一段要出自原话（大小写、标点不影响）
        let ok = add_card(
            &mut s,
            &CardInput {
                kind: "better",
                index: Some(3),
                original: "can i see the menu",
                better: "Could I have the menu, please?",
                note: "点餐时更常用",
                word: Some("pizza"),
            },
            at,
        )
        .unwrap();
        assert_eq!(ok.word, None);
        let err = add_card(
            &mut s,
            &CardInput {
                kind: "grammar",
                index: Some(2),
                original: "I reserve a table",
                better: "I reserved a table",
                note: "",
                word: None,
            },
            at,
        )
        .unwrap_err();
        assert!(err.contains("不在学生第 2 句的原话里"), "{err}");
        // 没有这一句；种类不对；和原话一样
        let mut bad = |kind: &'static str,
                       index: Option<i64>,
                       original: &'static str,
                       better: &'static str| {
            add_card(
                &mut s,
                &CardInput {
                    kind,
                    index,
                    original,
                    better,
                    note: "",
                    word: None,
                },
                at,
            )
        };
        assert!(bad("grammar", Some(9), "x", "y").is_err());
        assert!(bad("spelling", None, "menu", "menus").is_err());
        assert!(bad("better", None, "the menu", "The menu").is_err());
        // 不写 index：针对最近一句
        let latest = bad("better", None, "the menu", "your menu").unwrap();
        assert_eq!(latest.index, 3);
        assert_eq!(s.cards.len(), 3);
    }

    #[test]
    fn new_words_are_not_targets_and_are_deduplicated() {
        let mut s = session();
        note_word(&mut s, "waiter", "服务员", "The waiter brought the menu.").unwrap();
        note_word(&mut s, "Waiter", "侍者", "").unwrap();
        assert_eq!(s.new_words.len(), 1);
        assert_eq!(s.new_words[0].meaning, "侍者");
        assert!(note_word(&mut s, "menu", "菜单", "").is_err());
        assert!(note_word(&mut s, "服务员", "waiter", "").is_err());
        assert!(note_word(&mut s, "tip", "", "").is_err());
        note_word(&mut s, "check please", "买单", "").unwrap();
        assert_eq!(s.new_words.len(), 2);
    }

    #[test]
    fn summary_takes_word_use_from_the_record() {
        let mut s = session();
        review(&mut s, "menu", None, "good", "").unwrap();
        let summary = summarize(
            &s,
            "今天点餐的话说得很顺。",
            &[
                HighlightInput {
                    word: "menu",
                    index: None,
                    note: "很有礼貌",
                },
                // 没用过的、不在那句里的、不是目标词的都不收
                HighlightInput {
                    word: "confirm",
                    index: None,
                    note: "",
                },
                HighlightInput {
                    word: "reserve",
                    index: Some(1),
                    note: "",
                },
                HighlightInput {
                    word: "table",
                    index: None,
                    note: "",
                },
                HighlightInput {
                    word: "reserve",
                    index: Some(2),
                    note: "",
                },
            ],
            &[("Could I have the menu, please?".into(), "点餐时常用".into())],
            "下次试试 confirm",
        )
        .unwrap();
        let words: Vec<&str> = summary.highlights.iter().map(|h| h.word.as_str()).collect();
        assert_eq!(words, ["menu", "reserve"]);
        assert_eq!(
            summary.highlights[0].sentence,
            "Can I see the menu, please?"
        );
        assert_eq!(summary.used, ["reserve", "menu"]);
        assert_eq!(summary.used_well, ["menu"]);
        assert_eq!(summary.unused, ["confirm"]);
        assert_eq!(summary.sentences, 3);
        assert_eq!(summary.remember.len(), 1);
        assert!(summarize(&s, "", &[], &[], "").is_err());
        // 评价为用错的那次不算「用得好」
        review(&mut s, "menu", None, "wrong", "").unwrap();
        let summary = summarize(
            &s,
            "好",
            &[HighlightInput {
                word: "menu",
                index: None,
                note: "",
            }],
            &[],
            "",
        )
        .unwrap();
        assert!(summary.highlights.is_empty());
    }
}
