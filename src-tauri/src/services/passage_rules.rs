//! 短文库的确定性规则（纯函数）：篇幅、题组参数、模型提交的二次校验、选词填空与判分、计划选词范围。
//! 模型只负责写短文和出题；用了哪些词、空位是否在原文里、答案对不对都在这里判定（DECISIONS D05 / D23）。

use crate::types::passage::{
    ClozeResult, PassagePlan, PassagePlanItem, PassageQuestion, PassageSentence, PassageTargetWord,
    QuestionSetSpec,
};
use chrono::{Duration, NaiveDate};
use serde_json::Value;
use std::collections::HashSet;

/// 开放题满分
pub const OPEN_MAX_SCORE: i64 = 4;
/// 一篇短文至少要有几个目标词（必用词 + AI 挑选）；不设上限：内容质量优先，词多就把故事写丰富（D26）
pub const MIN_TARGET_WORDS: usize = 1;
/// AI 从来源里最多再挑几个词（超过一篇装得下的数量时，内容规划会拆成几篇）
pub const MAX_AI_PICK: i64 = 20;
/// 导入材料时最多标出几个重点词
pub const MAX_KEY_WORDS: usize = 12;
/// 重新挑选目标词：最多这么多个（与 submit_target_words 一致）
pub const MAX_SUGGESTED_TARGETS: usize = 20;
/// 交给 AI 挑选的候选词最多多少个
pub const MAX_POOL: usize = 120;

/// 篇幅（英文词数范围）：按英语水平，short / long 在标准上下浮动
pub fn length_range(level: &str, length: &str) -> (usize, usize) {
    let (min, max) = match level {
        "a1" => (60, 100),
        "a2" => (100, 160),
        "b1" => (160, 240),
        _ => (220, 320),
    };
    match length {
        "short" => (min * 2 / 3, min),
        "long" => (max, max * 3 / 2),
        _ => (min, max),
    }
}

/// 词汇理解的题型（都是四选一，代码判分）
pub const VOCAB_KINDS: [&str; 5] = [
    "word_match",
    "word_meaning",
    "word_context",
    "word_synonym",
    "word_fill",
];

/// 词汇题的数量（配对按组算）
fn vocab_total(spec: &QuestionSetSpec) -> i64 {
    spec.word_meaning + spec.word_context + spec.word_synonym + spec.word_fill + spec.word_match
}

/// 按练习方式检查题组参数：词汇理解只用词汇题型，阅读 / 听力只用原来的四种
pub fn validate_spec_for(mode: &str, spec: &QuestionSetSpec) -> Result<(), String> {
    if mode == "vocab" {
        let check = |name: &str, n: i64| {
            if (0..=10).contains(&n) {
                Ok(())
            } else {
                Err(format!("{} 的数量应在 0–10 之间", name))
            }
        };
        check("看词选释义", spec.word_meaning)?;
        check("语境义", spec.word_context)?;
        check("近义替换", spec.word_synonym)?;
        check("选词完成句子", spec.word_fill)?;
        if !(0..=3).contains(&spec.word_match) {
            return Err("词义配对应在 0–3 组之间".into());
        }
        if spec.cloze + spec.choice + spec.true_false + spec.open != 0 {
            return Err("词汇理解只能出词汇题".into());
        }
        if vocab_total(spec) == 0 {
            return Err("至少要有一道题".into());
        }
        return validate_difficulty(spec);
    }
    if vocab_total(spec) != 0 {
        return Err("阅读理解和听力不出词汇题".into());
    }
    validate_spec(spec)
}
/// 不经过出题弹窗时的默认题量（计划里缺题的练习自动出题用，D71），与 QuestionSetDialog 的默认一致：
/// 阅读 / 听力按短文水平；词汇理解固定一套（词汇不到 4 个时不出词义配对）。`difficulty` 为「设置 → 素材与计划」的出题难度（auto = 按水平）
pub fn default_spec(
    mode: &str,
    level: &str,
    difficulty: &str,
    vocab_count: usize,
) -> QuestionSetSpec {
    let difficulty = if difficulty.is_empty() || difficulty == "auto" {
        if level == "a1" {
            "basic"
        } else {
            "standard"
        }
    } else {
        difficulty
    };
    let empty = QuestionSetSpec {
        cloze: 0,
        choice: 0,
        true_false: 0,
        open: 0,
        word_meaning: 0,
        word_context: 0,
        word_synonym: 0,
        word_match: 0,
        word_fill: 0,
        difficulty: difficulty.to_string(),
    };
    if mode == "vocab" {
        return QuestionSetSpec {
            word_match: i64::from(vocab_count >= 4),
            word_meaning: 3,
            word_context: 3,
            word_synonym: 2,
            word_fill: 2,
            ..empty
        };
    }
    let (cloze, choice, true_false) = match level {
        "a1" => (4, 2, 3),
        "a2" => (5, 3, 2),
        _ => (6, 4, 2),
    };
    QuestionSetSpec {
        cloze,
        choice,
        true_false,
        open: 1,
        ..empty
    }
}

fn validate_difficulty(spec: &QuestionSetSpec) -> Result<(), String> {
    if !matches!(spec.difficulty.as_str(), "basic" | "standard" | "advanced") {
        return Err(format!(
            "难度应为 basic / standard / advanced，收到 {}",
            spec.difficulty
        ));
    }
    Ok(())
}

/// 题组参数是否合法（阅读 / 听力）；不合法返回原因
pub fn validate_spec(spec: &QuestionSetSpec) -> Result<(), String> {
    let check = |name: &str, n: i64, max: i64| {
        if (0..=max).contains(&n) {
            Ok(())
        } else {
            Err(format!("{} 的数量应在 0–{} 之间", name, max))
        }
    };
    check("选词填空", spec.cloze, 10)?;
    check("选择题", spec.choice, 8)?;
    check("判断题", spec.true_false, 8)?;
    check("开放题", spec.open, 3)?;
    if spec.cloze + spec.choice + spec.true_false + spec.open == 0 {
        return Err("至少要有一道题".into());
    }
    if !matches!(spec.difficulty.as_str(), "basic" | "standard" | "advanced") {
        return Err(format!(
            "难度应为 basic / standard / advanced，收到 {}",
            spec.difficulty
        ));
    }
    Ok(())
}

/// 一个单词可能的原形（词形库还原，不含它自己）
pub fn base_candidates(token: &str) -> Vec<String> {
    let t = token.trim().to_lowercase();
    crate::lemma::lemmas(&t)
        .into_iter()
        .filter(|l| *l != t)
        .collect()
}

/// 一段英文里的单词（字母与撇号）
pub fn words_of(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_ascii_alphabetic() && c != '\'')
        .map(|w| w.trim_matches('\''))
        .filter(|w| !w.is_empty())
}

/// 英文词数
pub fn english_word_count(sentences: &[PassageSentence]) -> usize {
    sentences.iter().map(|s| words_of(&s.en).count()).sum()
}

/// 文本里是否出现了某个词（含屈折形式与不规则动词，与前端 utils/passage.ts::textUses、sidecar 工具同规则）；
/// 词组与带连字符的词（well-known，分词时拆成两个词）按 [`phrase_spans`] 匹配
pub fn text_uses(text: &str, word: &str) -> bool {
    if is_phrase(word) || word.contains('-') {
        let tokens: Vec<&str> = words_of(text).collect();
        return !phrase_spans(&tokens, word).is_empty();
    }
    words_of(text).any(|t| crate::lemma::is_form_of(t, word))
}

/// 带空格的是词组
pub fn is_phrase(text: &str) -> bool {
    text.trim().contains(char::is_whitespace)
}

/// 提交里标注的词组写法（`[{phrase, text}]`，D47）：只保留属于这个词组、和词组对得上、并且原样出现在文本里的
pub fn annotated_forms(uses: &[Value], text: &str, phrase: &str) -> Vec<String> {
    let tokens: Vec<&str> = words_of(text).collect();
    let mut out: Vec<String> = Vec::new();
    for u in uses {
        let form = crate::types::wordbook::normalize_vocab(
            u.get("text").and_then(Value::as_str).unwrap_or_default(),
        );
        let owner = u.get("phrase").and_then(Value::as_str).unwrap_or_default();
        if form.is_empty()
            || !owner.trim().eq_ignore_ascii_case(phrase.trim())
            || !crate::lemma::form_matches_phrase(&form, phrase)
            || crate::lemma::phrase_spans(&tokens, "", std::slice::from_ref(&form)).is_empty()
            || out.iter().any(|f| f.eq_ignore_ascii_case(&form))
        {
            continue;
        }
        out.push(form);
    }
    out
}

/// 文本是否用到这个单词或词组（词组可带标注的写法）
pub fn text_uses_forms(text: &str, word: &str, forms: &[String]) -> bool {
    if forms.is_empty() {
        return text_uses(text, word);
    }
    let tokens: Vec<&str> = words_of(text).collect();
    !crate::lemma::phrase_spans(&tokens, word, forms).is_empty()
}

/// 词组在一串单词里出现的位置（[开始, 结束)，不重叠）：各词连着出现、每个词可以是任意词形
/// （gave up、made a decision）；拆开用的写法只认标注过的（见 [`crate::lemma::phrase_spans`]，D47）
pub fn phrase_spans(tokens: &[&str], phrase: &str) -> Vec<(usize, usize)> {
    crate::lemma::phrase_spans(tokens, phrase, &[])
}

/// 选词填空词库：答案（去重）+ 干扰词（不与答案重复，最多 3 个），按 `seed` 确定性打乱
pub fn cloze_bank(answers: &[String], distractors: &[String], seed: i64) -> Vec<String> {
    let mut bank: Vec<String> = Vec::new();
    for w in answers.iter().chain(distractors.iter().take(3)) {
        let w = w.trim();
        if !w.is_empty() && !bank.iter().any(|b| b.eq_ignore_ascii_case(w)) {
            bank.push(w.to_string());
        }
    }
    // 线性同余打乱：同一套题每次打开顺序一致
    let mut state = (seed as u64)
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    for i in (1..bank.len()).rev() {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let j = ((state >> 33) as usize) % (i + 1);
        bank.swap(i, j);
    }
    bank
}

/// 选词填空判分（忽略大小写与首尾空白）
pub fn grade_cloze(answer: &str, given: &str) -> bool {
    let norm = |x: &str| x.split_whitespace().collect::<Vec<_>>().join(" ");
    !given.trim().is_empty() && norm(given).eq_ignore_ascii_case(&norm(answer))
}

/// 客观题是否答对（开放题返回 None；选词填空单独判）
pub fn grade_objective(question: &PassageQuestion, given: &str) -> Option<bool> {
    match question.kind.as_str() {
        "choice" | "true_false" | "cloze" | "word_meaning" | "word_context" | "word_synonym"
        | "word_fill" | "word_match" => Some(
            question
                .answer
                .as_deref()
                .is_some_and(|a| grade_cloze(a, given)),
        ),
        _ => None,
    }
}

/// 计划的取词策略（可多选，取并集）
pub const PLAN_SCOPES: [&str; 6] = ["wrong", "weak", "recent", "upcoming", "mastered", "learned"];
/// 「最近学的」：最近几天第一次学
const RECENT_DAYS: i64 = 7;
/// 「快到复习」：接下来几天内到期（含已过期未复习）
const UPCOMING_DAYS: i64 = 3;

/// 计划里一个已学词的学习情况标签：
/// wrong 练习中答错过 / weak 记忆等级 1–2 / recent 最近 7 天第一次学 / upcoming 3 天内要复习 / mastered 记忆等级 ≥ 4
pub fn word_tags(
    srs_box: i64,
    wrong: i64,
    first_learned: Option<NaiveDate>,
    due: Option<NaiveDate>,
    today: NaiveDate,
) -> Vec<String> {
    let mut tags = Vec::new();
    if wrong > 0 {
        tags.push("wrong");
    }
    if (1..=2).contains(&srs_box) {
        tags.push("weak");
    }
    if first_learned.is_some_and(|d| d > today - Duration::days(RECENT_DAYS)) {
        tags.push("recent");
    }
    if due.is_some_and(|d| d <= today + Duration::days(UPCOMING_DAYS)) {
        tags.push("upcoming");
    }
    if srs_box >= 4 {
        tags.push("mastered");
    }
    tags.into_iter().map(String::from).collect()
}

/// 计划里的词是否落在所选取词策略内（并集；learned = 全部学过的）
pub fn in_plan_scopes(scopes: &[String], tags: &[String]) -> bool {
    scopes.is_empty()
        || scopes
            .iter()
            .any(|s| s == "learned" || tags.iter().any(|t| t == s))
}

/// AI 挑词的学习情况筛选（可多选，取并集；空 = 不限）：
/// new 没学过 / learning 学过未掌握 / wrong 常错 / mastered 已掌握
pub const PICK_STATUSES: [&str; 4] = ["new", "learning", "wrong", "mastered"];
/// AI 挑词的单词难度（相对学习者水平；空 = 不限）
pub const PICK_DIFFICULTIES: [&str; 3] = ["easy", "medium", "hard"];
/// AI 挑词的常用程度（空 = 不限）：common 日常常用 / advanced 也要书面、少见的
pub const PICK_FREQUENCIES: [&str; 2] = ["common", "advanced"];

/// 一个词的学习情况：`level` 是记忆等级（词汇本里的词取它在各计划里最高的，没进过计划为 0），`wrong` 是答错次数
pub fn learning_statuses(level: i64, wrong: i64) -> Vec<String> {
    let mut statuses = vec![match level {
        l if l >= 4 => "mastered",
        l if l >= 1 => "learning",
        _ => "new",
    }];
    if wrong > 0 {
        statuses.push("wrong");
    }
    statuses.into_iter().map(String::from).collect()
}

/// 词的学习情况是否落在筛选内（并集；空 = 不限）
pub fn in_pick_statuses(filter: &[String], statuses: &[String]) -> bool {
    filter.is_empty() || filter.iter().any(|f| statuses.contains(f))
}

/// 挑词偏好（难度、常用程度）→ 给模型的一行要求；都不限时为空
pub fn pick_preferences(difficulty: Option<&str>, frequency: Option<&str>) -> String {
    let mut parts = Vec::new();
    match difficulty {
        Some("easy") => parts.push("挑对这位学习者来说容易掌握的词"),
        Some("medium") => parts.push("挑难度适中、略高于这位学习者现有水平的词"),
        Some("hard") => parts.push("挑偏难、略高于这位学习者水平的词"),
        _ => {}
    }
    match frequency {
        Some("common") => parts.push("优先日常生活和常见文章里用得多的实用词"),
        Some("advanced") => parts.push("也要挑一些书面、较少见的词"),
        _ => {}
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("挑词偏好：{}。", parts.join("；"))
    }
}

/// 题组名称：`name` 为空时取下一个没用过的「第 N 套」（N 从已有套数 + 1 起）；与 `taken` 重名时加「（2）」「（3）」
pub fn unique_set_name(name: &str, taken: &[String]) -> String {
    let name = name.trim();
    let used = |n: &str| taken.iter().any(|t| t.trim() == n);
    if name.is_empty() {
        let mut n = taken.len() + 1;
        while used(&format!("第 {n} 套")) {
            n += 1;
        }
        return format!("第 {n} 套");
    }
    if !used(name) {
        return name.to_string();
    }
    let mut i = 2;
    while used(&format!("{name}（{i}）")) {
        i += 1;
    }
    format!("{name}（{i}）")
}

/// 手动输入的单词：单个英文单词（字母，可含连字符 / 撇号，2–30 字）
pub fn valid_extra_word(word: &str) -> bool {
    let w = word.trim();
    (2..=30).contains(&w.chars().count())
        && w.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && w.chars()
            .all(|c| c.is_ascii_alphabetic() || c == '-' || c == '\'')
}

/// 手动输入或 AI 给出的词汇是否合法：一个英文单词，或 2–6 个英文单词组成的词组（D45）
pub fn valid_vocab(text: &str) -> bool {
    let parts: Vec<&str> = text.split_whitespace().collect();
    match parts.len() {
        1 => valid_extra_word(parts[0]),
        2..=6 => {
            text.chars().count() <= 60
                && parts.iter().all(|p| {
                    p.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
                        && p.chars()
                            .all(|c| c.is_ascii_alphabetic() || c == '-' || c == '\'')
                })
        }
        _ => false,
    }
}

// ==================== 模型提交的二次校验 ====================

/// 提交里的一个数组字段（没有或不是数组时为空）
fn list(v: &Value, key: &str) -> Vec<Value> {
    v.get(key)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn text(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

fn opt_text(v: &Value, key: &str) -> Option<String> {
    Some(text(v, key)).filter(|s| !s.is_empty())
}

fn strings(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// 校验后的短文（尚未入库）
#[derive(Debug, Clone, PartialEq)]
pub struct GeneratedPassage {
    pub title: String,
    pub sentences: Vec<PassageSentence>,
    /// 必用词 + AI 实际挑选并用到的词
    pub target_words: Vec<PassageTargetWord>,
    pub word_count: usize,
    /// AI 给的标签名（入库时给短文加上；不是 AI 写的为空）
    pub tags: Vec<String>,
}

/// `submit_passage` 的参数 → 合格的短文。必用词都要出现；AI 挑的词只接受候选池里、且确实用在正文里的，最多 `ai_pick` 个
pub fn passage_from_submission(
    details: &Value,
    required: &[PassageTargetWord],
    pool: &[PassageTargetWord],
    ai_pick: usize,
) -> Result<GeneratedPassage, String> {
    let title = text(details, "title");
    if title.is_empty() {
        return Err("缺少标题".into());
    }
    let sentences: Vec<PassageSentence> = details
        .get("sentences")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|s| PassageSentence {
            en: text(s, "en").replace("[[", "").replace("]]", ""),
            zh: text(s, "zh"),
            paragraph: false,
            start_ms: None,
            end_ms: None,
        })
        .filter(|s| !s.en.is_empty())
        .collect();
    if sentences.len() < 3 {
        return Err("短文少于 3 句".into());
    }
    if sentences.iter().any(|s| s.zh.is_empty()) {
        return Err("有句子缺少中文翻译".into());
    }
    let plain = sentences
        .iter()
        .map(|s| s.en.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    // 词组在正文里的写法（AI 标注，核对过的才用）
    let uses: Vec<Value> = details
        .get("phrase_uses")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let with_forms = |w: &PassageTargetWord| PassageTargetWord {
        forms: if is_phrase(&w.word) {
            annotated_forms(&uses, &plain, &w.word)
        } else {
            Vec::new()
        },
        ..w.clone()
    };
    let missing: Vec<&str> = required
        .iter()
        .filter(|w| !text_uses_forms(&plain, &w.word, &with_forms(w).forms))
        .map(|w| w.word.as_str())
        .collect();
    if !missing.is_empty() {
        return Err(format!("正文没有用到必用词：{}", missing.join(", ")));
    }
    let word_count = english_word_count(&sentences);
    if word_count < 30 {
        return Err("短文太短".into());
    }

    let mut targets: Vec<PassageTargetWord> = required
        .iter()
        .map(|w| PassageTargetWord {
            required: true,
            ..with_forms(w)
        })
        .collect();
    let mut seen: HashSet<String> = targets.iter().map(|w| w.word.to_lowercase()).collect();
    let mut picked = 0;
    for chosen in strings(details, "chosen_words") {
        if picked >= ai_pick {
            break;
        }
        let Some(word) = pool.iter().find(|w| w.word.eq_ignore_ascii_case(&chosen)) else {
            continue;
        };
        let word = with_forms(word);
        if text_uses_forms(&plain, &word.word, &word.forms) && seen.insert(word.word.to_lowercase())
        {
            targets.push(PassageTargetWord {
                required: false,
                ..word
            });
            picked += 1;
        }
    }
    Ok(GeneratedPassage {
        title,
        sentences,
        target_words: targets,
        word_count,
        tags: crate::services::tag::tags_from_submission(details),
    })
}

/// 内容规划最多几篇
pub const MAX_PLAN_ITEMS: usize = 4;

/// 构思的四个部分（提交里的键 → 给用户看的标签）
const OUTLINE_PARTS: [(&str, &str); 4] = [
    ("goal", "主角与目标"),
    ("problem", "麻烦或意外"),
    ("turn", "发展与解决"),
    ("ending", "结尾"),
];

/// `submit_passage_plan` 的参数 → 内容规划。
/// 词只接受必用词与候选池里的词（AI 挑的合计不超过 `ai_pick`），每个词只归一篇；漏掉的必用词补进词最少的那篇；没有词的篇目丢弃
///
/// `free`：按描述生成，没有候选池，AI 自己选的英文单词（合法的单词形式）也接受，最多 `ai_pick` 个
pub fn plan_from_submission(
    details: &Value,
    required: &[PassageTargetWord],
    pool: &[PassageTargetWord],
    ai_pick: usize,
    free: bool,
) -> Result<PassagePlan, String> {
    let mut used: HashSet<String> = HashSet::new();
    let mut picked = 0;
    let mut items: Vec<PassagePlanItem> = Vec::new();
    let passages = details
        .get("passages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for p in passages.iter().take(MAX_PLAN_ITEMS) {
        let outline = p.get("outline").cloned().unwrap_or(Value::Null);
        let idea = OUTLINE_PARTS
            .iter()
            .filter_map(|(key, label)| {
                Some(text(&outline, key))
                    .filter(|t| !t.is_empty())
                    .map(|t| format!("{}：{}", label, t))
            })
            .collect::<Vec<_>>()
            .join("\n");
        let mut words = Vec::new();
        for w in strings(p, "words") {
            let key = w.to_lowercase();
            if used.contains(&key) {
                continue;
            }
            if let Some(r) = required.iter().find(|r| r.word.eq_ignore_ascii_case(&w)) {
                used.insert(key);
                words.push(PassageTargetWord {
                    required: true,
                    ..r.clone()
                });
            } else if picked < ai_pick {
                if let Some(c) = pool.iter().find(|c| c.word.eq_ignore_ascii_case(&w)) {
                    used.insert(key);
                    picked += 1;
                    words.push(PassageTargetWord {
                        required: false,
                        ..c.clone()
                    });
                } else if free && valid_vocab(&w) {
                    used.insert(key);
                    picked += 1;
                    words.push(PassageTargetWord {
                        word_id: None,
                        word: w.trim().to_string(),
                        required: false,
                        meaning: None,
                        forms: Vec::new(),
                    });
                }
            }
        }
        let length = match text(p, "length").as_str() {
            l @ ("short" | "long") => l.to_string(),
            _ => "standard".to_string(),
        };
        items.push(PassagePlanItem {
            title: text(p, "title"),
            idea,
            words,
            length,
        });
    }
    // 没有构思或没有词的篇目先丢掉，再把漏掉的必用词补进词最少的那篇
    items.retain(|i| !i.words.is_empty() && !i.idea.is_empty());
    if items.is_empty() {
        return Err("规划里没有可写的短文".into());
    }
    for r in required {
        if used.insert(r.word.to_lowercase()) {
            if let Some(item) = items.iter_mut().min_by_key(|i| i.words.len()) {
                item.words.push(PassageTargetWord {
                    required: true,
                    ..r.clone()
                });
            }
        }
    }
    let mut adjustments: Vec<String> = Vec::new();
    for a in strings(details, "adjustments") {
        let a: String = a.trim().chars().take(30).collect();
        if !a.is_empty() && !adjustments.contains(&a) {
            adjustments.push(a);
        }
    }
    adjustments.truncate(4);
    Ok(PassagePlan {
        items,
        note: text(details, "note"),
        adjustments,
    })
}

/// 校验后的新题目（尚未入库）
#[derive(Debug, Clone, PartialEq)]
pub struct NewQuestion {
    pub kind: String,
    pub stem: String,
    pub options: Vec<String>,
    pub answer: Option<String>,
    pub explanation: Option<String>,
    pub reference_answer: Option<String>,
    pub rubric: Vec<String>,
    pub sentence_index: Option<i64>,
    /// 词汇理解：练的是哪个词、题干句子的中文
    pub word: Option<String>,
    pub stem_zh: Option<String>,
}

/// 校验后的题组（尚未入库）
#[derive(Debug, Clone, PartialEq)]
pub struct GeneratedQuestionSet {
    pub questions: Vec<NewQuestion>,
    pub cloze_distractors: Vec<String>,
}

/// 句子里与 `word` 写法一致（忽略大小写）的那个词；没有返回 None
/// 空位在句子里的原文写法：单词按整词找；词组（gave up）要在句子里连着出现，返回原文那一段
pub(crate) fn token_in_sentence<'a>(sentence: &'a str, word: &str) -> Option<&'a str> {
    let want: Vec<&str> = words_of(word).collect();
    match want.len() {
        0 => None,
        1 => words_of(sentence).find(|t| t.eq_ignore_ascii_case(want[0])),
        n => {
            // 句子里每个词的位置（字节区间），找连着的 n 个词逐个相等
            let base = sentence.as_ptr() as usize;
            let spans: Vec<(usize, usize)> = words_of(sentence)
                .map(|t| {
                    let start = t.as_ptr() as usize - base;
                    (start, start + t.len())
                })
                .collect();
            spans.windows(n).find_map(|w| {
                let matched = w
                    .iter()
                    .zip(&want)
                    .all(|(&(a, b), x)| sentence[a..b].eq_ignore_ascii_case(x));
                let between_ok = w.windows(2).all(|p| {
                    sentence[p[0].1..p[1].0]
                        .chars()
                        .all(|c| c == ' ' || c == '-')
                });
                (matched && between_ok).then(|| &sentence[w[0].0..w[n - 1].1])
            })
        }
    }
}

/// `submit_vocab_questions` 的参数 → 合格的词汇理解题组（D66）。不合格的题目丢弃：
/// 词不是这篇的词汇、句子没用到这个词、不是正好 4 个不重复的选项、答案下标不对、正确的释义里用了这个词本身、中文缺失。
/// 各题型最多取 `spec` 的数量；用的是原文句子时记下句子序号；一道都不剩时报错
pub fn vocab_questions_from_submission(
    details: &Value,
    targets: &[crate::types::passage::PassageTargetWord],
    sentences: &[crate::types::passage::PassageSentence],
    spec: &QuestionSetSpec,
) -> Result<GeneratedQuestionSet, String> {
    let want = |kind: &str| match kind {
        "word_meaning" => spec.word_meaning,
        "word_context" => spec.word_context,
        "word_synonym" => spec.word_synonym,
        "word_fill" => spec.word_fill,
        _ => 0,
    };
    let normalize = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut questions: Vec<NewQuestion> = Vec::new();
    let mut seen: Vec<(String, String, String)> = Vec::new();
    for q in list(details, "questions") {
        let kind = text(&q, "kind");
        if !VOCAB_KINDS.contains(&kind.as_str())
            || questions.iter().filter(|x| x.kind == kind).count() as i64 >= want(&kind)
        {
            continue;
        }
        let Some(target) = targets
            .iter()
            .find(|t| t.word.eq_ignore_ascii_case(text(&q, "word").trim()))
        else {
            continue;
        };
        let sentence = normalize(&text(&q, "sentence"));
        // 选词完成句子：句子里留一个空（___），不写出这个词；其他题型：句子里要用到这个词
        let fill = kind == "word_fill";
        let has_blank = sentence.matches("___").count() >= 1;
        if sentence.is_empty()
            || (fill && !has_blank)
            || (!fill
                && !text_uses_forms(&sentence, &target.word, &target.forms)
                && !text_uses(&sentence, &target.word))
        {
            continue;
        }
        let options: Vec<String> = list(&q, "options")
            .iter()
            .filter_map(|o| o.as_str().map(normalize))
            .collect();
        let mut lower: Vec<String> = options.iter().map(|o| o.to_lowercase()).collect();
        lower.sort();
        lower.dedup();
        if options.len() != 4 || lower.len() != 4 || options.iter().any(|o| o.is_empty()) {
            continue;
        }
        let Some(answer) = q
            .get("answer")
            .and_then(Value::as_i64)
            .filter(|a| (0..4).contains(a))
        else {
            continue;
        };
        let correct = &options[answer as usize];
        // 交了答案原文时要和下标指的选项一致（下标标错的题丢弃，回归 BUG01）
        let answer_text = normalize(&text(&q, "answer_text"));
        if !answer_text.is_empty() && !answer_text.eq_ignore_ascii_case(correct) {
            continue;
        }
        if kind == "word_synonym" {
            if options.iter().any(|o| o.eq_ignore_ascii_case(&target.word)) {
                continue;
            }
        } else if fill {
            // 正确的那个就是这个词（可以是变形）
            if !text_uses(correct, &target.word) {
                continue;
            }
        } else if text_uses(correct, &target.word) {
            continue;
        }
        let (sentence_zh, meaning_zh, explanation) = (
            text(&q, "sentence_zh"),
            text(&q, "meaning_zh"),
            text(&q, "explanation"),
        );
        if sentence_zh.is_empty() || meaning_zh.is_empty() || explanation.is_empty() {
            continue;
        }
        let key = (
            kind.clone(),
            target.word.to_lowercase(),
            sentence.to_lowercase(),
        );
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let sentence_index = sentences
            .iter()
            .position(|s| normalize(&s.en).eq_ignore_ascii_case(&sentence))
            .map(|i| i as i64);
        questions.push(NewQuestion {
            kind,
            stem: sentence,
            options,
            answer: Some(answer.to_string()),
            explanation: Some(format!(
                "「{}」在这里是「{}」。{}",
                target.word, meaning_zh, explanation
            )),
            reference_answer: None,
            rubric: Vec::new(),
            sentence_index,
            word: Some(target.word.clone()),
            stem_zh: Some(sentence_zh),
        });
    }
    questions.extend(match_groups(details, targets, spec.word_match));
    if questions.is_empty() {
        return Err("没有合格的题目".into());
    }
    // 按题型排好（看词选释义 → 语境义 → 近义替换），同一题型里保持 AI 给的顺序
    questions.sort_by_key(|q| VOCAB_KINDS.iter().position(|k| *k == q.kind));
    Ok(GeneratedQuestionSet {
        questions,
        cloze_distractors: Vec::new(),
    })
}

/// 词义配对（`match_groups`）→ 每个词一道题：同一组共用一份打乱的定义列表（词条的定义 + 0–2 条干扰定义），answer 是它的定义下标。
/// 一组至少 4 个合格的词才要（词是这篇的词汇、不重复、定义不空且不出现这个词本身）；定义不能重复；最多 `groups` 组
fn match_groups(
    details: &Value,
    targets: &[crate::types::passage::PassageTargetWord],
    groups: i64,
) -> Vec<NewQuestion> {
    let normalize = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = Vec::new();
    for g in list(details, "match_groups")
        .iter()
        .take(groups.max(0) as usize)
    {
        let mut items: Vec<(String, String, String)> = Vec::new();
        for item in list(g, "items") {
            let Some(target) = targets
                .iter()
                .find(|t| t.word.eq_ignore_ascii_case(text(&item, "word").trim()))
            else {
                continue;
            };
            let definition = normalize(&text(&item, "definition"));
            if definition.is_empty()
                || text_uses(&definition, &target.word)
                || items.iter().any(|(w, d, _)| {
                    w.eq_ignore_ascii_case(&target.word) || d.eq_ignore_ascii_case(&definition)
                })
            {
                continue;
            }
            items.push((target.word.clone(), definition, text(&item, "meaning_zh")));
            if items.len() == 8 {
                break;
            }
        }
        if items.len() < 4 {
            continue;
        }
        let mut definitions: Vec<String> = items.iter().map(|(_, d, _)| d.clone()).collect();
        for extra in list(g, "extra_definitions")
            .iter()
            .filter_map(Value::as_str)
            .map(normalize)
        {
            if definitions.len() >= items.len() + 2 {
                break;
            }
            if !extra.is_empty()
                && !definitions.iter().any(|d| d.eq_ignore_ascii_case(&extra))
                && !items.iter().any(|(w, ..)| text_uses(&extra, w))
            {
                definitions.push(extra);
            }
        }
        // 打乱定义：按文字的散列排（同一组每次一样，和词的顺序无关）
        let hash = |s: &str| {
            s.bytes().fold(1469598103934665603u64, |h, b| {
                (h ^ b as u64).wrapping_mul(1099511628211)
            })
        };
        definitions.sort_by_key(|d| hash(d));
        for (word, definition, meaning_zh) in items {
            let answer = definitions
                .iter()
                .position(|d| *d == definition)
                .unwrap_or(0);
            out.push(NewQuestion {
                kind: "word_match".into(),
                stem: word.clone(),
                options: definitions.clone(),
                answer: Some(answer.to_string()),
                explanation: (!meaning_zh.is_empty())
                    .then(|| format!("「{}」是「{}」。", word, meaning_zh)),
                reference_answer: None,
                rubric: Vec::new(),
                sentence_index: None,
                word: Some(word),
                stem_zh: None,
            });
        }
    }
    out
}

/// `submit_questions` 的参数 → 合格的题组。不合格的题目丢弃；各题型最多取 `spec` 的数量；一道都不剩时报错
pub fn questions_from_submission(
    details: &Value,
    sentences: &[PassageSentence],
    spec: &QuestionSetSpec,
) -> Result<GeneratedQuestionSet, String> {
    let list = |key: &str| -> Vec<Value> {
        details
            .get(key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let mut questions = Vec::new();

    // 选词填空：空位必须是该句里真实出现的词，同一个词只挖一次，同一句最多两个空
    let mut used_words: HashSet<String> = HashSet::new();
    let mut per_sentence: std::collections::HashMap<i64, Vec<(usize, usize)>> = Default::default();
    // (句子序号, 空位在句中的位置, 题目)
    let mut cloze: Vec<(i64, usize, NewQuestion)> = Vec::new();
    for item in list("cloze") {
        if cloze.len() as i64 >= spec.cloze {
            break;
        }
        let Some(index) = item.get("sentence").and_then(Value::as_i64).map(|n| n - 1) else {
            continue;
        };
        let Some(sentence) = usize::try_from(index).ok().and_then(|i| sentences.get(i)) else {
            continue;
        };
        let Some(token) = token_in_sentence(&sentence.en, &text(&item, "word")) else {
            continue;
        };
        // 空位在句中的位置；同一句最多两个空，且不能和已有的空重叠（gave up 与 up）
        let start = token.as_ptr() as usize - sentence.en.as_ptr() as usize;
        let range = (start, start + token.len());
        let taken = per_sentence.entry(index).or_default();
        if taken.len() >= 2
            || taken.iter().any(|&(a, b)| range.0 < b && a < range.1)
            || used_words.contains(&token.to_lowercase())
        {
            continue;
        }
        used_words.insert(token.to_lowercase());
        taken.push(range);
        cloze.push((
            index,
            start,
            NewQuestion {
                kind: "cloze".into(),
                stem: token.to_string(),
                options: Vec::new(),
                answer: Some(token.to_string()),
                explanation: opt_text(&item, "hint"),
                reference_answer: None,
                rubric: Vec::new(),
                sentence_index: Some(index),
                word: None,
                stem_zh: None,
            },
        ));
    }
    // 按原文顺序排列空位（先按句子，同一句里按位置）
    cloze.sort_by_key(|(sentence, start, _)| (*sentence, *start));
    questions.extend(cloze.into_iter().map(|(_, _, q)| q));

    for q in list("choice").into_iter().take(spec.choice.max(0) as usize) {
        let options = strings(&q, "options");
        let distinct: HashSet<String> = options.iter().map(|o| o.to_lowercase()).collect();
        let answer = q.get("answer").and_then(Value::as_i64);
        let stem = text(&q, "stem");
        let valid = !stem.is_empty()
            && (3..=4).contains(&options.len())
            && distinct.len() == options.len()
            && answer.is_some_and(|a| a >= 0 && (a as usize) < options.len());
        if valid {
            questions.push(NewQuestion {
                kind: "choice".into(),
                stem,
                options,
                answer: answer.map(|a| a.to_string()),
                explanation: opt_text(&q, "explanation"),
                reference_answer: None,
                rubric: Vec::new(),
                sentence_index: None,
                word: None,
                stem_zh: None,
            });
        }
    }
    for q in list("true_false")
        .into_iter()
        .take(spec.true_false.max(0) as usize)
    {
        let stem = text(&q, "statement");
        if let (false, Some(answer)) = (stem.is_empty(), q.get("answer").and_then(Value::as_bool)) {
            questions.push(NewQuestion {
                kind: "true_false".into(),
                stem,
                options: Vec::new(),
                answer: Some(answer.to_string()),
                explanation: opt_text(&q, "explanation"),
                reference_answer: None,
                rubric: Vec::new(),
                sentence_index: None,
                word: None,
                stem_zh: None,
            });
        }
    }
    for q in list("open").into_iter().take(spec.open.max(0) as usize) {
        let stem = text(&q, "question");
        let rubric: Vec<String> = strings(&q, "rubric").into_iter().take(4).collect();
        let reference = opt_text(&q, "reference_answer");
        if !stem.is_empty() && reference.is_some() && !rubric.is_empty() {
            questions.push(NewQuestion {
                kind: "open".into(),
                stem,
                options: Vec::new(),
                answer: None,
                explanation: None,
                reference_answer: reference,
                rubric,
                sentence_index: None,
                word: None,
                stem_zh: None,
            });
        }
    }
    if questions.is_empty() {
        return Err("没有合格的题目".into());
    }
    let answers: HashSet<String> = used_words;
    let cloze_distractors = strings(details, "cloze_distractors")
        .into_iter()
        .filter(|d| !answers.contains(&d.to_lowercase()) && valid_extra_word(d))
        .take(3)
        .collect();
    Ok(GeneratedQuestionSet {
        questions,
        cloze_distractors,
    })
}

/// `submit_grade` 的参数 → 每道开放题的（得分, 评语, 改进示例），按题目顺序；缺的题为 None
pub fn grades_from_submission(
    details: &Value,
    count: usize,
) -> Vec<Option<(i64, String, Option<String>)>> {
    let grades = details
        .get("grades")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    (0..count)
        .map(|i| {
            let g = grades
                .iter()
                .find(|g| g.get("index").and_then(Value::as_i64) == Some(i as i64 + 1))?;
            let score = g
                .get("score")
                .and_then(Value::as_i64)?
                .clamp(0, OPEN_MAX_SCORE);
            let feedback = text(g, "feedback");
            (!feedback.is_empty()).then(|| (score, feedback, opt_text(g, "suggestion")))
        })
        .collect()
}

/// 选词填空的结果（按题目顺序）
pub fn grade_cloze_questions(
    questions: &[PassageQuestion],
    given: &dyn Fn(i64) -> String,
) -> Vec<ClozeResult> {
    questions
        .iter()
        .filter(|q| q.kind == "cloze")
        .map(|q| {
            let answer = q.answer.clone().unwrap_or_default();
            let value = given(q.id).trim().to_string();
            ClozeResult {
                question_id: q.id,
                correct: grade_cloze(&answer, &value),
                answer,
                given: value,
            }
        })
        .collect()
}

/// 导入材料的翻译结果（英文原文不经模型，以导入请求的句子为准）
#[derive(Debug, Clone, PartialEq)]
pub struct Translation {
    /// 与原文逐句对应
    pub zh: Vec<String>,
    pub title: String,
    pub level: String,
    /// （原形, 中文意思, 词组在原文里的写法）：在原文里出现过、去重，最多 MAX_KEY_WORDS 个
    pub key_words: Vec<(String, String, Vec<String>)>,
    /// AI 给的标签名
    pub tags: Vec<String>,
}

/// `submit_translation` 的参数 → 校正后的翻译：每句都要有译文；水平夹到 a1–b2；
/// 重点词只留原文里真的出现的（含屈折形式），去重
pub fn translation_from_submission(
    details: &Value,
    sentences: &[String],
    key_words: bool,
) -> Result<Translation, String> {
    let mut zh = vec![String::new(); sentences.len()];
    for item in details
        .get("translations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let index = item.get("index").and_then(Value::as_i64).unwrap_or(0);
        if index >= 1 && (index as usize) <= sentences.len() {
            zh[index as usize - 1] = text(item, "zh");
        }
    }
    if let Some(missing) = zh.iter().position(|t| t.is_empty()) {
        return Err(format!("第 {} 句没有译文", missing + 1));
    }
    let level = text(details, "level").to_lowercase();
    let level = if ["a1", "a2", "b1", "b2"].contains(&level.as_str()) {
        level
    } else {
        "b2".to_string()
    };
    let words = if key_words {
        vocab_from_submission(
            details.get("key_words"),
            &sentences.join(" "),
            MAX_KEY_WORDS,
        )
    } else {
        Vec::new()
    };
    Ok(Translation {
        zh,
        title: text(details, "title"),
        level,
        key_words: words,
        tags: crate::services::tag::tags_from_submission(details),
    })
}

/// AI 从原文里挑的词（导入材料的重点词、重新挑选的目标词）→ （原形, 中文意思, 词组在原文里的写法）：
/// 单词或词组、在原文里出现过（含变形）、去重，最多 `max` 个
pub fn vocab_from_submission(
    items: Option<&Value>,
    full_text: &str,
    max: usize,
) -> Vec<(String, String, Vec<String>)> {
    let mut words: Vec<(String, String, Vec<String>)> = Vec::new();
    for item in items.and_then(Value::as_array).into_iter().flatten() {
        let word = crate::types::wordbook::normalize_vocab(&text(item, "word"));
        let meaning = text(item, "meaning");
        // 词组在原文里的写法（AI 标注，核对过的才用，D47）
        let uses: Vec<Value> = item
            .get("uses")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|t| serde_json::json!({ "phrase": word, "text": t }))
            .collect();
        let forms = if is_phrase(&word) {
            annotated_forms(&uses, full_text, &word)
        } else {
            Vec::new()
        };
        // 单词或词组（D45）
        let valid = valid_vocab(&word)
            && text_uses_forms(full_text, &word, &forms)
            && !words.iter().any(|(w, _, _)| w.eq_ignore_ascii_case(&word));
        if valid && words.len() < max {
            words.push((word, meaning, forms));
        }
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phrases_match_inflected_and_notation_forms() {
        let toks = |t: &'static str| words_of(t).collect::<Vec<_>>();
        assert!(text_uses("She gave up smoking.", "give up"));
        assert!(text_uses("He is giving up.", "give up"));
        // 拆开用的写法只认标注过的（D47），不靠规则猜
        assert!(!text_uses("Please pick it up.", "pick up"));
        assert!(text_uses("They made a decision.", "make a decision"));
        assert!(text_uses(
            "I take care of my little sister.",
            "take care of sb"
        ));
        assert!(text_uses("It broke the ice.", "break the ice"));
        assert!(!text_uses("The ice broke.", "break the ice"));
        assert!(!text_uses("Give me the cup.", "give up"));
        assert_eq!(
            phrase_spans(&toks("look after it and look after him"), "look after"),
            vec![(0, 2), (4, 6)]
        );
        assert!(text_uses("We gave up.", "give up"));
    }
    use crate::types::common::Id;
    use serde_json::json;

    #[test]
    fn set_names_never_repeat() {
        let taken = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(unique_set_name("", &[]), "第 1 套");
        assert_eq!(unique_set_name(" ", &taken(&["第 1 套"])), "第 2 套");
        // 几套同时生成：先保存的占了「第 2 套」，后保存的顺延
        assert_eq!(
            unique_set_name("", &taken(&["第 1 套", "第 2 套"])),
            "第 3 套"
        );
        // 删过中间的：从套数 + 1 起找没用过的
        assert_eq!(
            unique_set_name("", &taken(&["第 1 套", "第 3 套"])),
            "第 4 套"
        );
        assert_eq!(
            unique_set_name("期中复习", &taken(&["第 1 套"])),
            "期中复习"
        );
        assert_eq!(
            unique_set_name("期中复习", &taken(&["期中复习"])),
            "期中复习（2）"
        );
        assert_eq!(
            unique_set_name("期中复习", &taken(&["期中复习", "期中复习（2）"])),
            "期中复习（3）"
        );
    }

    #[test]
    fn picked_vocab_must_appear_in_text_and_is_deduplicated() {
        let items = json!([
            { "word": "policy", "meaning": "政策" },
            { "word": "Policy", "meaning": "重复" },
            { "word": "give up", "meaning": "放弃", "uses": ["gave it up"] },
            { "word": "airport", "meaning": "不在原文" },
            { "word": "decide", "meaning": "决定" }
        ]);
        let text = "The new policy failed, so they gave it up. They decided to wait.";
        let out = vocab_from_submission(Some(&items), text, 10);
        assert_eq!(
            out.iter().map(|(w, _, _)| w.as_str()).collect::<Vec<_>>(),
            ["policy", "give up", "decide"]
        );
        assert_eq!(out[1].2, vec!["gave it up".to_string()]);
        assert_eq!(vocab_from_submission(Some(&items), text, 1).len(), 1);
    }

    #[test]
    fn translation_keeps_order_clamps_level_and_filters_key_words() {
        let sentences = vec![
            "Tom ran home.".to_string(),
            "His cat was hungry.".to_string(),
        ];
        let details = json!({
            "translations": [{"index": 2, "zh": "他的猫饿了。"}, {"index": 1, "zh": "汤姆跑回家。"}],
            "title": "Tom",
            "level": "C1",
            "key_words": [
                {"word": "run", "meaning": "跑"},
                {"word": "hungry", "meaning": "饿的"},
                {"word": "Hungry", "meaning": "重复"},
                {"word": "dog", "meaning": "不在原文"}
            ]
        });
        let t = translation_from_submission(&details, &sentences, true).unwrap();
        assert_eq!(t.zh, vec!["汤姆跑回家。", "他的猫饿了。"]);
        assert_eq!(t.level, "b2");
        assert_eq!(
            t.key_words
                .iter()
                .map(|(w, _, _)| w.as_str())
                .collect::<Vec<_>>(),
            ["run", "hungry"]
        );
        // 不要求重点词时忽略
        assert!(translation_from_submission(&details, &sentences, false)
            .unwrap()
            .key_words
            .is_empty());
        // 缺一句：不合格
        let missing = json!({"translations": [{"index": 1, "zh": "汤姆跑回家。"}], "title": "T", "level": "a1"});
        assert!(translation_from_submission(&missing, &sentences, false).is_err());
    }

    fn target(id: Id, word: &str) -> PassageTargetWord {
        PassageTargetWord {
            word_id: Some(id),
            word: word.into(),
            required: false,
            meaning: None,
            forms: Vec::new(),
        }
    }

    fn spec(cloze: i64, choice: i64, true_false: i64, open: i64) -> QuestionSetSpec {
        QuestionSetSpec {
            cloze,
            choice,
            true_false,
            open,
            word_meaning: 0,
            word_context: 0,
            word_synonym: 0,
            word_match: 0,
            word_fill: 0,
            difficulty: "standard".into(),
        }
    }

    fn vocab_spec(meaning: i64, context: i64, synonym: i64) -> QuestionSetSpec {
        QuestionSetSpec {
            word_meaning: meaning,
            word_context: context,
            word_synonym: synonym,
            word_match: 0,
            word_fill: 0,
            ..spec(0, 0, 0, 0)
        }
    }

    #[test]
    fn vocab_spec_only_allows_vocab_kinds() {
        assert!(validate_spec_for("vocab", &vocab_spec(4, 4, 2)).is_ok());
        assert!(validate_spec_for("vocab", &vocab_spec(0, 0, 0)).is_err());
        assert!(validate_spec_for("vocab", &vocab_spec(11, 0, 0)).is_err());
        assert!(validate_spec_for(
            "vocab",
            &QuestionSetSpec {
                choice: 1,
                ..vocab_spec(1, 0, 0)
            }
        )
        .is_err());
        assert!(validate_spec_for("reading", &vocab_spec(1, 0, 0)).is_err());
        assert!(validate_spec_for("listening", &spec(0, 3, 2, 0)).is_ok());
    }

    #[test]
    fn vocab_questions_keep_only_valid_ones() {
        let target = |w: &str| crate::types::passage::PassageTargetWord {
            word_id: None,
            word: w.into(),
            required: false,
            meaning: Some("给".into()),
            forms: vec![],
        };
        let targets = vec![target("give"), target("ticket")];
        let q = |kind: &str, word: &str, sentence: &str, options: [&str; 4], answer: i64| {
            json!({
                "kind": kind, "word": word, "sentence": sentence, "options": options, "answer": answer,
                "sentence_zh": "中文", "meaning_zh": "意思", "explanation": "原因",
            })
        };
        let ok_options = [
            "to hand something to someone",
            "to stop trying",
            "to make a sound",
            "to break apart",
        ];
        let details = json!({ "questions": [
            // 原文句子：记下句子序号
            q("word_context", "give", "Tom gave his tickets to Ann.", ok_options, 0),
            // 不是这篇的词汇：丢掉
            q("word_meaning", "apple", "I eat an apple.", ok_options, 0),
            // 句子里没用到这个词：丢掉
            q("word_meaning", "give", "Thank you very much.", ok_options, 0),
            // 正确释义里用了这个词本身：丢掉
            q("word_meaning", "give", "Give me the cup.", ["to give something", "to stop", "to sing", "to run"], 0),
            // 只有 3 个选项：丢掉（用数组补一个空串会被当成空选项）
            json!({ "kind": "word_meaning", "word": "give", "sentence": "Give me the cup.", "options": ["a", "b", "c"], "answer": 0,
                    "sentence_zh": "中", "meaning_zh": "意", "explanation": "解" }),
            // 答案原文对不上下标指的选项（下标标错）：丢掉（回归 BUG01）
            json!({ "kind": "word_synonym", "word": "ticket", "sentence": "I lost my ticket.", "options": ["pass", "ticket stub book", "coin", "letter"],
                    "answer": 0, "answer_text": "coin", "sentence_zh": "中", "meaning_zh": "意", "explanation": "解" }),
            // 近义替换：合格
            q("word_synonym", "ticket", "I lost my ticket.", ["pass", "ticket stub book", "coin", "letter"], 0),
            // 超过请求数量的同题型：不要
            q("word_context", "ticket", "The tickets are cheap.", ["a card that lets you travel", "a coin", "a song", "a road"], 0),
        ]});
        let sentences = vec![PassageSentence {
            en: "Tom gave his tickets to Ann.".into(),
            zh: String::new(),
            paragraph: false,
            start_ms: None,
            end_ms: None,
        }];
        let set =
            vocab_questions_from_submission(&details, &targets, &sentences, &vocab_spec(1, 1, 1))
                .unwrap();
        let kinds: Vec<&str> = set.questions.iter().map(|q| q.kind.as_str()).collect();
        assert_eq!(kinds, ["word_context", "word_synonym"]);
        assert_eq!(set.questions[0].sentence_index, Some(0));
        assert_eq!(set.questions[0].word.as_deref(), Some("give"));
        assert_eq!(set.questions[0].stem_zh.as_deref(), Some("中文"));
        assert!(set.questions[0]
            .explanation
            .as_deref()
            .unwrap()
            .contains("意思"));
        // 一道都不剩：报错
        assert!(vocab_questions_from_submission(
            &json!({ "questions": [] }),
            &targets,
            &sentences,
            &vocab_spec(1, 0, 0)
        )
        .is_err());
    }

    #[test]
    fn word_fill_and_match_groups() {
        let target = |w: &str| crate::types::passage::PassageTargetWord {
            word_id: None,
            word: w.into(),
            required: false,
            meaning: None,
            forms: vec![],
        };
        let targets: Vec<_> = ["variable", "coefficient", "constant", "term", "product"]
            .iter()
            .map(|w| target(w))
            .collect();
        let spec = QuestionSetSpec {
            word_fill: 1,
            word_match: 1,
            ..vocab_spec(0, 0, 0)
        };
        let fill = |sentence: &str, options: [&str; 4], answer: i64| {
            json!({ "kind": "word_fill", "word": "coefficient", "sentence": sentence, "options": options, "answer": answer,
                    "sentence_zh": "中", "meaning_zh": "系数", "explanation": "解" })
        };
        let item = |w: &str, d: &str| json!({ "word": w, "definition": d, "meaning_zh": "意思" });
        let details = json!({
            "questions": [
                // 没有空：丢掉
                fill("In 7y, 7 is the coefficient.", ["coefficient", "constant", "term", "variable"], 0),
                // 正确的不是这个词：丢掉
                fill("In 7y, 7 is the ___.", ["constant", "coefficient", "term", "variable"], 0),
                fill("In the term 7y, 7 is the ___.", ["constant", "coefficient", "term", "variable"], 1),
            ],
            "match_groups": [{
                "items": [
                    item("variable", "A letter used to represent an unknown number."),
                    item("coefficient", "The number in front of a letter."),
                    item("constant", "A number that does not change."),
                    item("term", "Each part of an expression separated by + or - signs."),
                    // 定义里用了这个词本身：这一条丢掉，其余 4 个够一组
                    item("product", "The product of two numbers."),
                ],
                "extra_definitions": ["The result of dividing one number by another.", "A small raised number."],
            }],
        });
        let set = vocab_questions_from_submission(&details, &targets, &[], &spec).unwrap();
        let kinds: Vec<&str> = set.questions.iter().map(|q| q.kind.as_str()).collect();
        assert_eq!(
            kinds,
            [
                "word_match",
                "word_match",
                "word_match",
                "word_match",
                "word_fill"
            ]
        );
        // 配对：同一份定义（4 + 2 条干扰），每个词的答案指向自己的定义
        let defs = &set.questions[0].options;
        assert_eq!(defs.len(), 6);
        for q in &set.questions[..4] {
            assert_eq!(&q.options, defs);
            let i: usize = q.answer.as_deref().unwrap().parse().unwrap();
            assert!(!defs[i]
                .to_lowercase()
                .contains(&q.word.as_deref().unwrap().to_lowercase()));
        }
        assert_eq!(set.questions[4].stem, "In the term 7y, 7 is the ___.");
    }

    fn sentences() -> Vec<PassageSentence> {
        [
            "Tom has his passport and two tickets.",
            "He walks to customs with his luggage.",
            "The officer looks at his passport and smiles at him.",
            "Then Tom finds his gate and waits for the plane with his family.",
        ]
        .iter()
        .map(|en| PassageSentence {
            en: en.to_string(),
            zh: "中文".into(),
            paragraph: false,
            start_ms: None,
            end_ms: None,
        })
        .collect()
    }

    #[test]
    fn inflections_match_common_forms_only() {
        for (t, w) in [
            ("tickets", "ticket"),
            ("boxes", "box"),
            ("making", "make"),
            ("carried", "carry"),
            ("stopped", "stop"),
            ("Passport", "passport"),
            ("bigger", "big"),
        ] {
            assert!(crate::lemma::is_form_of(t, w), "{t} ~ {w}");
        }
        for (t, w) in [
            ("cat", "car"),
            ("gates", "gatekeeper"),
            ("pass", "passport"),
        ] {
            assert!(!crate::lemma::is_form_of(t, w), "{t} !~ {w}");
        }
    }

    #[test]
    fn spec_validation() {
        assert!(validate_spec(&spec(5, 3, 2, 1)).is_ok());
        assert!(validate_spec(&spec(0, 0, 0, 0)).is_err());
        assert!(validate_spec(&spec(11, 0, 0, 0)).is_err());
        let mut s = spec(1, 0, 0, 0);
        s.difficulty = "hard".into();
        assert!(validate_spec(&s).is_err());
    }

    #[test]
    fn cloze_bank_is_answers_plus_distractors_and_stable() {
        let answers = vec!["passport".to_string(), "gate".to_string()];
        let bank = cloze_bank(&answers, &["Gate".into(), "visa".into()], 7);
        assert_eq!(bank.len(), 3);
        assert!(bank.contains(&"visa".to_string()));
        assert_eq!(
            bank,
            cloze_bank(&answers, &["Gate".into(), "visa".into()], 7)
        );
    }

    #[test]
    fn grading_is_case_insensitive() {
        assert!(grade_cloze("Passport", " passport "));
        assert!(!grade_cloze("gate", ""));
        let q = PassageQuestion {
            id: 1,
            kind: "true_false".into(),
            stem: "s".into(),
            options: vec![],
            answer: Some("false".into()),
            explanation: None,
            reference_answer: None,
            rubric: vec![],
            sentence_index: None,
            word: None,
            stem_zh: None,
        };
        assert_eq!(grade_objective(&q, "False"), Some(true));
        assert_eq!(grade_objective(&q, "true"), Some(false));
        let open = PassageQuestion {
            kind: "open".into(),
            ..q
        };
        assert_eq!(grade_objective(&open, "anything"), None);
    }

    #[test]
    fn pick_statuses_and_preferences() {
        let st = |level, wrong| learning_statuses(level, wrong);
        assert_eq!(st(0, 0), vec!["new"]);
        assert_eq!(st(2, 1), vec!["learning", "wrong"]);
        assert_eq!(st(5, 0), vec!["mastered"]);
        let filter = |f: &[&str]| f.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(in_pick_statuses(&[], &st(0, 0)));
        assert!(in_pick_statuses(&filter(&["wrong", "new"]), &st(3, 2)));
        assert!(!in_pick_statuses(&filter(&["learning"]), &st(4, 0)));
        assert_eq!(pick_preferences(None, None), "");
        assert_eq!(
            pick_preferences(Some("easy"), Some("common")),
            "挑词偏好：挑对这位学习者来说容易掌握的词；优先日常生活和常见文章里用得多的实用词。"
        );
    }

    #[test]
    fn plan_word_tags_and_scopes() {
        let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let today = d("2026-10-07");
        let tags = |srs_box, wrong, first: Option<&str>, due: Option<&str>| {
            word_tags(srs_box, wrong, first.map(d), due.map(d), today)
        };
        assert_eq!(
            tags(1, 1, Some("2026-10-07"), Some("2026-10-08")),
            vec!["wrong", "weak", "recent", "upcoming"]
        );
        assert_eq!(
            tags(3, 0, Some("2026-09-30"), Some("2026-10-11")),
            Vec::<String>::new()
        );
        assert_eq!(
            tags(3, 0, Some("2026-10-01"), Some("2026-10-10")),
            vec!["recent", "upcoming"]
        );
        assert_eq!(
            tags(5, 0, None, Some("2026-10-02")),
            vec!["upcoming", "mastered"]
        );
        let scopes = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let t = scopes(&["weak"]);
        assert!(in_plan_scopes(&scopes(&["wrong", "weak"]), &t));
        assert!(!in_plan_scopes(&scopes(&["wrong", "mastered"]), &t));
        assert!(in_plan_scopes(&scopes(&["learned"]), &[]));
        assert!(in_plan_scopes(&[], &[]));
    }

    #[test]
    fn extra_words_are_single_english_words() {
        assert!(
            valid_extra_word("check-in") && valid_extra_word("don't") && valid_extra_word(" Visa ")
        );
        assert!(
            !valid_extra_word("a") && !valid_extra_word("海关") && !valid_extra_word("two words")
        );
    }

    fn passage_submission() -> Value {
        json!({
            "title": "At the Airport",
            "sentences": sentences().iter().map(|s| json!({"en": s.en, "zh": s.zh})).collect::<Vec<_>>(),
            "chosen_words": ["gate", "luggage", "visa", "Gate", "customs"]
        })
    }

    #[test]
    fn passage_requires_all_required_words_and_keeps_only_used_pool_picks() {
        let required = vec![target(1, "passport"), target(2, "ticket")];
        let pool = vec![
            target(3, "gate"),
            target(4, "luggage"),
            target(5, "visa"),
            target(6, "customs"),
        ];
        let p = passage_from_submission(&passage_submission(), &required, &pool, 2).unwrap();
        let words: Vec<(&str, bool)> = p
            .target_words
            .iter()
            .map(|w| (w.word.as_str(), w.required))
            .collect();
        // visa 不在正文里；Gate 重复；最多挑 2 个
        assert_eq!(
            words,
            vec![
                ("passport", true),
                ("ticket", true),
                ("gate", false),
                ("luggage", false)
            ]
        );
        assert!(p.word_count >= 30);

        let missing = vec![target(1, "passport"), target(9, "hotel")];
        assert!(
            passage_from_submission(&passage_submission(), &missing, &pool, 2)
                .unwrap_err()
                .contains("hotel")
        );
        let mut no_title = passage_submission();
        no_title["title"] = json!("");
        assert!(passage_from_submission(&no_title, &required, &pool, 2).is_err());
    }

    #[test]
    fn questions_keep_valid_cloze_in_text_order_and_cap_counts() {
        let details = json!({
            "cloze": [
                {"sentence": 2, "word": "customs", "hint": "海关"},
                {"sentence": 1, "word": "passport"},
                {"sentence": 3, "word": "passport"},
                {"sentence": 1, "word": "hotel"},
                {"sentence": 9, "word": "gate"},
                {"sentence": 4, "word": "gate"}
            ],
            "cloze_distractors": ["visa", "customs", "two words", "hotel"],
            "choice": [
                {"stem": "What does Tom show?", "options": ["his ticket", "his passport", "his bag"], "answer": 1, "explanation": "第三句"},
                {"stem": "Bad", "options": ["a", "a", "b"], "answer": 0},
                {"stem": "Extra", "options": ["a", "b", "c"], "answer": 0}
            ],
            "true_false": [{"statement": "Tom has three tickets.", "answer": false, "explanation": "两张"}],
            "open": [{"question": "Where would you like to fly?", "reference_answer": "I want to fly to Paris.", "rubric": ["说出地点"]}]
        });
        let set = questions_from_submission(&details, &sentences(), &spec(3, 2, 2, 1)).unwrap();
        let cloze: Vec<(String, Option<i64>)> = set
            .questions
            .iter()
            .filter(|q| q.kind == "cloze")
            .map(|q| (q.stem.clone(), q.sentence_index))
            .collect();
        // 同词只挖一次、不在句中的词与越界句子丢弃、按原文顺序
        assert_eq!(
            cloze,
            vec![
                ("passport".to_string(), Some(0)),
                ("customs".to_string(), Some(1)),
                ("gate".to_string(), Some(3))
            ]
        );
        assert_eq!(
            set.questions.iter().filter(|q| q.kind == "choice").count(),
            1
        );
        assert_eq!(
            set.questions
                .iter()
                .filter(|q| q.kind == "true_false")
                .count(),
            1
        );
        assert_eq!(set.questions.iter().filter(|q| q.kind == "open").count(), 1);
        assert_eq!(set.cloze_distractors, vec!["visa", "hotel"]);
        assert!(questions_from_submission(&json!({}), &sentences(), &spec(3, 0, 0, 0)).is_err());
    }

    #[test]
    fn plan_keeps_known_words_once_and_fills_missing_required() {
        let mut required = vec![
            target(1, "passport"),
            target(2, "customs"),
            target(3, "hotel"),
        ];
        for r in &mut required {
            r.required = true;
        }
        let pool = vec![target(10, "gate"), target(11, "map"), target(12, "menu")];
        let details = json!({
            "note": "两个场景，拆成两篇更自然",
            "passages": [
                {"title": "At the Airport", "length": "short",
                 "outline": {"goal": "Tom 去机场", "problem": "护照找不到", "turn": "妈妈找到了", "ending": "顺利登机"},
                 "words": ["passport", "customs", "gate", "apple", "Passport"]},
                {"title": "The Hotel", "length": "weird",
                 "outline": {"goal": "入住酒店", "problem": "房间搞错了", "turn": "前台换房", "ending": "睡个好觉"},
                 "words": ["map", "menu"]},
                {"title": "Empty", "outline": {"goal": "x"}, "words": []}
            ]
        });
        let plan = plan_from_submission(&details, &required, &pool, 2, false).unwrap();
        assert_eq!(plan.note, "两个场景，拆成两篇更自然");
        assert_eq!(plan.items.len(), 2);
        let words = |i: usize| {
            plan.items[i]
                .words
                .iter()
                .map(|w| (w.word.as_str(), w.required))
                .collect::<Vec<_>>()
        };
        // apple 不在来源里；Passport 重复；AI 最多挑 2 个（gate、map），menu 被丢弃；漏掉的 hotel 补进词最少的第 2 篇
        assert_eq!(
            words(0),
            vec![("passport", true), ("customs", true), ("gate", false)]
        );
        assert_eq!(words(1), vec![("map", false), ("hotel", true)]);
        assert_eq!(plan.items[0].length, "short");
        assert_eq!(plan.items[1].length, "standard");
        assert!(plan.items[0]
            .idea
            .starts_with("主角与目标：Tom 去机场\n麻烦或意外：护照找不到"));
        assert!(
            plan_from_submission(&json!({"passages": []}), &required, &pool, 0, false).is_err()
        );
        // 按描述生成：没有候选池，接受 AI 自己选的合法单词（不合法的、超出上限的丢掉）
        let free = json!({"passages": [{"title": "Dinosaurs", "outline": {"goal": "a", "problem": "b", "turn": "c", "ending": "d"},
            "words": ["fossil", "Jurassic", "两个字", "fossil", "predator"], "length": "standard"}]});
        let plan = plan_from_submission(&free, &[], &[], 2, true).unwrap();
        assert_eq!(
            plan.items[0]
                .words
                .iter()
                .map(|w| w.word.as_str())
                .collect::<Vec<_>>(),
            vec!["fossil", "Jurassic"]
        );
        assert!(plan_from_submission(&free, &[], &[], 2, false).is_err());
    }

    #[test]
    fn grades_are_matched_by_index_and_clamped() {
        let details = json!({"grades": [
            {"index": 2, "score": 9, "feedback": "很好", "suggestion": "Try ..."},
            {"index": 1, "score": 2, "feedback": "说出了地点"}
        ]});
        let grades = grades_from_submission(&details, 3);
        assert_eq!(grades[0], Some((2, "说出了地点".into(), None)));
        assert_eq!(grades[1], Some((4, "很好".into(), Some("Try ...".into()))));
        assert_eq!(grades[2], None);
    }

    #[test]
    fn cloze_blank_can_be_a_contiguous_phrase() {
        assert_eq!(
            token_in_sentence("She Gave up her toys.", "gave up"),
            Some("Gave up")
        );
        assert_eq!(token_in_sentence("Pick it up.", "pick up"), None);
        assert_eq!(token_in_sentence("I like toys.", "toys"), Some("toys"));
        assert!(grade_cloze("gave up", " gave  up "));
    }

    #[test]
    fn base_candidates_reverse_inflections() {
        assert!(base_candidates("fossils").contains(&"fossil".to_string()));
        assert!(base_candidates("studied").contains(&"study".to_string()));
        assert!(base_candidates("making").contains(&"make".to_string()));
        assert!(base_candidates("stopped").contains(&"stop".to_string()));
        assert!(base_candidates("went").contains(&"go".to_string()));
        assert!(base_candidates("cat").is_empty());
    }

    #[test]
    fn uses_irregular_forms_and_hyphenated_words() {
        assert!(text_uses("Tom bought a cake.", "buy"));
        assert!(text_uses("It is a well-known fact.", "well-known"));
        assert!(text_uses("It is a well-known fact.", "a well-known fact"));
        assert!(text_uses("She made a decision.", "make a decision"));
        assert!(!text_uses("It is known.", "well-known"));
    }

    #[test]
    fn passage_phrases_use_annotated_forms() {
        let required = vec![PassageTargetWord {
            word_id: None,
            word: "pick up".into(),
            required: true,
            meaning: None,
            forms: Vec::new(),
        }];
        let sentences = json!([
            {"en": "Tom saw a little red ball on the floor of the big kitchen.", "zh": "汤姆看到厨房地上有个小红球。"},
            {"en": "He picked it up and put it in the box near the door.", "zh": "他把它捡起来放进门边的盒子里。"},
            {"en": "Then his mother smiled and gave him a cookie for helping.", "zh": "妈妈笑了，给了他一块饼干。"}
        ]);
        let without = json!({"title": "The Ball", "sentences": sentences, "chosen_words": []});
        assert!(passage_from_submission(&without, &required, &[], 0).is_err());
        let with = json!({"title": "The Ball", "sentences": sentences, "chosen_words": [],
            "phrase_uses": [{"phrase": "pick up", "text": "picked it up"}, {"phrase": "pick up", "text": "put it down"}]});
        let p = passage_from_submission(&with, &required, &[], 0).unwrap();
        assert_eq!(p.target_words[0].forms, vec!["picked it up".to_string()]);
    }
}
