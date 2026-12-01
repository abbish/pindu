//! 英文 → Kokoro 的音素串（misaki 音标）。不用 espeak-ng（GPL），按这个顺序找读音：
//! 1. misaki 词典（gold 优先、silver 兜底；美音 / 英音各一套，随模型下载）；
//! 2. 去掉常见后缀查词干再拼回（-s / -ed / -ing / -ly / -er …，misaki 自己也这么做）；
//! 3. CMU 发音词典（ARPAbet 换成 misaki 音标）；
//! 4. 都没有：逐个字母念。
//!
//! 数字读成英文（整数、小数）；`a` / `the` 按后面的音变读法。标点保留为停顿。

use std::collections::HashMap;
use std::sync::OnceLock;

/// 一套口音的词典：小写或原样的词 → 默认读音
pub struct Lexicon {
    words: HashMap<String, String>,
    british: bool,
}

impl Lexicon {
    /// 从 misaki 的 gold / silver 两个 JSON 建词典（gold 优先）；值可能是按词性分的读音，取 DEFAULT
    pub fn from_json(gold: &str, silver: &str, british: bool) -> Result<Self, String> {
        let mut words = HashMap::new();
        for raw in [gold, silver] {
            let map: HashMap<String, serde_json::Value> =
                serde_json::from_str(raw).map_err(|e| format!("读音词典格式不对：{e}"))?;
            for (word, value) in map {
                let pron = match value {
                    serde_json::Value::String(s) => Some(s),
                    serde_json::Value::Object(o) => o
                        .get("DEFAULT")
                        .and_then(|v| v.as_str())
                        .or_else(|| o.values().find_map(|v| v.as_str()))
                        .map(str::to_string),
                    _ => None,
                };
                if let Some(p) = pron.filter(|p| !p.is_empty()) {
                    words.entry(word).or_insert(p);
                }
            }
        }
        Ok(Self { words, british })
    }

    #[cfg(test)]
    pub fn from_pairs(pairs: &[(&str, &str)], british: bool) -> Self {
        Self {
            words: pairs
                .iter()
                .map(|(w, p)| (w.to_string(), p.to_string()))
                .collect(),
            british,
        }
    }

    fn get(&self, word: &str) -> Option<&str> {
        let lower = word.to_lowercase();
        let mut cap = lower.clone();
        if let Some(first) = cap.get_mut(0..1) {
            first.make_ascii_uppercase();
        }
        [word.to_string(), lower, cap, word.to_uppercase()]
            .iter()
            .find_map(|k| self.words.get(k))
            .map(String::as_str)
    }

    /// 一个词的读音：词典 → 去后缀 → CMU → None
    fn word(&self, word: &str) -> Option<String> {
        if let Some(p) = self.get(word) {
            return Some(p.to_string());
        }
        if let Some(p) = self.stemmed(&word.to_lowercase()) {
            return Some(p);
        }
        cmu(&word.to_lowercase(), self.british)
    }

    /// 词典里只有词干：-s / -ed / -ing 等按词干末尾的音拼上后缀
    fn stemmed(&self, word: &str) -> Option<String> {
        // 几种可能的词干：先都在词典里找，再都在 CMU 里找（mak 在 CMU 里有，但 making 的词干是 make）
        let pick = |candidates: &[String]| {
            candidates
                .iter()
                .find_map(|w| self.get(w).map(str::to_string))
                .or_else(|| candidates.iter().find_map(|w| cmu(w, self.british)))
        };
        let schwa_i = if self.british { "ɪ" } else { "ᵻ" };
        // 's 所有格与 -s 复数 / 三单
        let plural: Vec<String> = [("'s", ""), ("ies", "y"), ("es", ""), ("s", "")]
            .iter()
            .filter_map(|(cut, add)| {
                word.strip_suffix(cut)
                    .filter(|s| s.len() >= 2)
                    .map(|stem| format!("{stem}{add}"))
            })
            .collect();
        if let Some(p) = pick(&plural) {
            return Some(add_s(&p, schwa_i));
        }
        // -ed：walked、liked、tried、stopped
        for (cut, add) in [("ied", "y"), ("ed", ""), ("d", "")] {
            if let Some(stem) = word.strip_suffix(cut).filter(|s| s.len() >= 2) {
                let candidates = [format!("{stem}{add}"), format!("{stem}e"), undouble(stem)];
                if let Some(p) = pick(&candidates) {
                    return Some(add_ed(&p, schwa_i));
                }
            }
        }
        // -ing：walking、making、stopping
        if let Some(stem) = word.strip_suffix("ing").filter(|s| s.len() >= 2) {
            let candidates = [stem.to_string(), format!("{stem}e"), undouble(stem)];
            if let Some(p) = pick(&candidates) {
                return Some(format!("{p}ɪŋ"));
            }
        }
        let er = if self.british { "ə" } else { "əɹ" };
        for (cut, restore, add) in [
            ("ily", "y", "əli"),
            ("ly", "", "li"),
            ("ness", "", "nəs"),
            ("ment", "", "mənt"),
            ("ful", "", "fəl"),
            ("less", "", "ləs"),
            ("ier", "y", "iəɹ"),
            ("er", "", er),
            ("est", "", "ɪst"),
            ("able", "", "əbəl"),
        ] {
            if let Some(stem) = word.strip_suffix(cut).filter(|s| s.len() >= 3) {
                let candidates = [
                    format!("{stem}{restore}"),
                    format!("{stem}e"),
                    undouble(stem),
                ];
                if let Some(p) = pick(&candidates) {
                    let p = if restore == "y" {
                        p.strip_suffix('i').unwrap_or(&p).to_string()
                    } else {
                        p
                    };
                    return Some(format!("{p}{add}"));
                }
            }
        }
        None
    }
}

/// stopp → stop
fn undouble(stem: &str) -> String {
    let b = stem.as_bytes();
    if b.len() >= 3 && b[b.len() - 1] == b[b.len() - 2] {
        stem[..stem.len() - 1].to_string()
    } else {
        stem.to_string()
    }
}

/// 最后一个发音字符（跳过重音、长音符号）
fn last_sound(p: &str) -> Option<char> {
    p.chars().rev().find(|c| !matches!(c, 'ˈ' | 'ˌ' | 'ː'))
}

fn add_s(p: &str, schwa_i: &str) -> String {
    match last_sound(p) {
        Some('s' | 'z' | 'ʃ' | 'ʒ' | 'ʧ' | 'ʤ') => format!("{p}{schwa_i}z"),
        Some('p' | 't' | 'k' | 'f' | 'θ') => format!("{p}s"),
        _ => format!("{p}z"),
    }
}

fn add_ed(p: &str, schwa_i: &str) -> String {
    match last_sound(p) {
        Some('t' | 'd') => format!("{p}{schwa_i}d"),
        Some('p' | 'k' | 'f' | 'θ' | 's' | 'ʃ' | 'ʧ') => format!("{p}t"),
        _ => format!("{p}d"),
    }
}

/// CMU 词典（ARPAbet）→ misaki 音标；美音 / 英音只在 R 音与个别元音上不同
fn cmu(word: &str, british: bool) -> Option<String> {
    static DICT: OnceLock<HashMap<String, &'static str>> = OnceLock::new();
    let dict = DICT.get_or_init(|| {
        let mut map = HashMap::new();
        for line in crate::pronunciation::dict::CMUDICT.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            let Some((head, phones)) = line.split_once(char::is_whitespace) else {
                continue;
            };
            // 只取第一种读法：`word(2)` 是另一种
            if head.contains('(') {
                continue;
            }
            map.entry(head.to_lowercase()).or_insert(phones.trim());
        }
        map
    });
    let phones = dict.get(word)?;
    let mut out = String::new();
    for phone in phones.split_whitespace() {
        let base: String = phone.chars().filter(|c| c.is_ascii_alphabetic()).collect();
        let stress = phone.chars().find(|c| c.is_ascii_digit());
        let sym = match (base.as_str(), stress) {
            ("AH", Some('0')) => "ə",
            ("ER", Some('0')) if british => "ə",
            ("ER", Some('0')) => "əɹ",
            ("ER", _) if british => "ɜː",
            ("ER", _) => "ɜɹ",
            ("AA", _) => "ɑ",
            ("AE", _) => "æ",
            ("AH", _) => "ʌ",
            ("AO", _) => "ɔ",
            ("AW", _) => "W",
            ("AY", _) => "I",
            ("EH", _) => "ɛ",
            ("EY", _) => "A",
            ("IH", _) => "ɪ",
            ("IY", _) => "i",
            ("OW", _) if british => "Q",
            ("OW", _) => "O",
            ("OY", _) => "Y",
            ("UH", _) => "ʊ",
            ("UW", _) => "u",
            ("B", _) => "b",
            ("CH", _) => "ʧ",
            ("D", _) => "d",
            ("DH", _) => "ð",
            ("F", _) => "f",
            ("G", _) => "ɡ",
            ("HH", _) => "h",
            ("JH", _) => "ʤ",
            ("K", _) => "k",
            ("L", _) => "l",
            ("M", _) => "m",
            ("N", _) => "n",
            ("NG", _) => "ŋ",
            ("P", _) => "p",
            ("R", _) => "ɹ",
            ("S", _) => "s",
            ("SH", _) => "ʃ",
            ("T", _) => "t",
            ("TH", _) => "θ",
            ("V", _) => "v",
            ("W", _) => "w",
            ("Y", _) => "j",
            ("Z", _) => "z",
            ("ZH", _) => "ʒ",
            _ => return None,
        };
        match stress {
            Some('1') => out.push('ˈ'),
            Some('2') => out.push('ˌ'),
            _ => {}
        }
        out.push_str(sym);
    }
    (!out.is_empty()).then_some(out)
}

/// 文字里的一段：词、数字或标点
#[derive(Debug, PartialEq)]
enum Token {
    Word(String),
    Number(String),
    Punct(char),
}

fn tokenize(text: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_ascii_alphabetic() {
            let start = i;
            // 词里可以有撇号（don't、Tom's）；连字符拆成两个词
            while i < chars.len()
                && (chars[i].is_ascii_alphabetic()
                    || (matches!(chars[i], '\'' | '’')
                        && chars.get(i + 1).is_some_and(|n| n.is_ascii_alphabetic())))
            {
                i += 1;
            }
            let word: String = chars[start..i]
                .iter()
                .map(|&c| if c == '’' { '\'' } else { c })
                .collect();
            out.push(Token::Word(word));
            continue;
        }
        let currency = c == '$' && chars.get(i + 1).is_some_and(|n| n.is_ascii_digit());
        if c.is_ascii_digit() || currency {
            let start = i;
            if currency {
                i += 1;
            }
            while i < chars.len()
                && (chars[i].is_ascii_digit()
                    || (matches!(chars[i], '.' | ',')
                        && chars.get(i + 1).is_some_and(|n| n.is_ascii_digit())))
            {
                i += 1;
            }
            // 紧跟的 %、序数（1st 2nd 3rd 4th）与复数（1990s）跟数字一起读
            if chars.get(i) == Some(&'%') {
                i += 1;
            } else {
                let mut end = i;
                while end < chars.len() && chars[end].is_ascii_alphabetic() {
                    end += 1;
                }
                let suffix: String = chars[i..end].iter().collect::<String>().to_lowercase();
                if matches!(suffix.as_str(), "st" | "nd" | "rd" | "th" | "s") {
                    i = end;
                }
            }
            out.push(Token::Number(chars[start..i].iter().collect()));
            continue;
        }
        let punct = match c {
            '.' | '!' | '?' | ',' | ';' | ':' | '—' | '…' => Some(c),
            '-' | '–'
                if chars.get(i + 1) == Some(&' ') || chars.get(i.wrapping_sub(1)) == Some(&' ') =>
            {
                Some('—')
            }
            '(' | ')' => Some(','),
            _ => None,
        };
        if let Some(p) = punct {
            out.push(Token::Punct(p));
        }
        i += 1;
    }
    out
}

const ONES: [&str; 20] = [
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
];
const TENS: [&str; 10] = [
    "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];

fn below_thousand(n: u64, out: &mut Vec<String>) {
    if n >= 100 {
        out.push(ONES[(n / 100) as usize].to_string());
        out.push("hundred".to_string());
        if n.is_multiple_of(100) {
            return;
        }
        out.push("and".to_string());
    }
    let r = n % 100;
    if r < 20 {
        out.push(ONES[r as usize].to_string());
    } else {
        out.push(TENS[(r / 10) as usize].to_string());
        if !r.is_multiple_of(10) {
            out.push(ONES[(r % 10) as usize].to_string());
        }
    }
}

/// 数字读成英文的词：1,234.5 → one thousand two hundred and thirty four point five；
/// 年份两位两位读（1990 → nineteen ninety），带上 $ / % / 序数 / 复数（$5、50%、3rd、1990s）
fn number_words(raw: &str) -> Vec<String> {
    let (currency, raw) = match raw.strip_prefix('$') {
        Some(rest) => (true, rest),
        None => (false, raw),
    };
    let (percent, raw) = match raw.strip_suffix('%') {
        Some(rest) => (true, rest),
        None => (false, raw),
    };
    let digits_end = raw
        .find(|c: char| c.is_ascii_alphabetic())
        .unwrap_or(raw.len());
    let (raw, suffix) = raw.split_at(digits_end);
    let suffix = suffix.to_lowercase();

    // 年份：四位整数，没有货币 / 百分号 / 序数（1990s 也算）
    let mut out = if currency
        || percent
        || !matches!(suffix.as_str(), "" | "s")
        || raw.contains([',', '.'])
    {
        plain_number_words(raw, currency)
    } else {
        match raw.parse::<u64>() {
            Ok(n) if raw.len() == 4 && is_year(n) => year_words(n),
            _ => plain_number_words(raw, currency),
        }
    };
    if let Some(last) = out.last_mut() {
        match suffix.as_str() {
            "st" | "nd" | "rd" | "th" => *last = ordinal(last),
            "s" => {
                *last = match last.strip_suffix('y') {
                    Some(stem) => format!("{stem}ies"),
                    None if last.ends_with('x') => format!("{last}es"),
                    None => format!("{last}s"),
                }
            }
            _ => {}
        }
    }
    if percent {
        out.push("percent".to_string());
    }
    out
}

/// 像年份的四位数（1100–1999、2010–2099；2000–2009 按普通数字读 two thousand five）
fn is_year(n: u64) -> bool {
    (1100..=1999).contains(&n) || (2010..=2099).contains(&n)
}

/// 年份两位两位读：1990 → nineteen ninety，1905 → nineteen oh five，1800 → eighteen hundred
fn year_words(n: u64) -> Vec<String> {
    let mut out = Vec::new();
    below_thousand(n / 100, &mut out);
    let lo = n % 100;
    if lo == 0 {
        out.push("hundred".to_string());
    } else if lo < 10 {
        out.push("oh".to_string());
        out.push(ONES[lo as usize].to_string());
    } else {
        below_thousand(lo, &mut out);
    }
    out
}

/// 基数词变序数词：one → first，twenty → twentieth
fn ordinal(word: &str) -> String {
    match word {
        "one" => "first".to_string(),
        "two" => "second".to_string(),
        "three" => "third".to_string(),
        "five" => "fifth".to_string(),
        "eight" => "eighth".to_string(),
        "nine" => "ninth".to_string(),
        "twelve" => "twelfth".to_string(),
        w => match w.strip_suffix('y') {
            Some(stem) => format!("{stem}ieth"),
            None => format!("{w}th"),
        },
    }
}

/// 普通数字；货币时读成 five dollars（and fifty cents）
fn plain_number_words(raw: &str, currency: bool) -> Vec<String> {
    let cleaned: String = raw.chars().filter(|&c| c != ',').collect();
    let (int, frac) = cleaned.split_once('.').unwrap_or((&cleaned, ""));
    if currency {
        let mut out = plain_number_words(int, false);
        out.push(if int == "1" { "dollar" } else { "dollars" }.to_string());
        if frac.len() == 2 && frac != "00" {
            out.push("and".to_string());
            let cents = frac.parse::<u64>().unwrap_or(0);
            below_thousand(cents, &mut out);
            out.push(if cents == 1 { "cent" } else { "cents" }.to_string());
        }
        return out;
    }
    let mut out = Vec::new();
    match int.parse::<u64>() {
        // 太长的（电话、编号）逐位念
        Err(_) => out.extend(
            int.chars()
                .filter_map(|d| d.to_digit(10))
                .map(|d| ONES[d as usize].to_string()),
        ),
        Ok(n) if n >= 1_000_000_000_000 => out.extend(
            int.chars()
                .filter_map(|d| d.to_digit(10))
                .map(|d| ONES[d as usize].to_string()),
        ),
        Ok(0) => out.push("zero".to_string()),
        Ok(mut n) => {
            let mut groups = Vec::new();
            for scale in ["", "thousand", "million", "billion"] {
                groups.push((n % 1000, scale));
                n /= 1000;
                if n == 0 {
                    break;
                }
            }
            for (value, scale) in groups.into_iter().rev() {
                if value == 0 {
                    continue;
                }
                below_thousand(value, &mut out);
                if !scale.is_empty() {
                    out.push(scale.to_string());
                }
            }
        }
    }
    if !frac.is_empty() {
        out.push("point".to_string());
        out.extend(
            frac.chars()
                .filter_map(|d| d.to_digit(10))
                .map(|d| ONES[d as usize].to_string()),
        );
    }
    out
}

fn starts_with_vowel_sound(p: &str) -> bool {
    p.chars()
        .find(|c| !matches!(c, 'ˈ' | 'ˌ'))
        .is_some_and(|c| "aeiouæɑɒɔəɛɜɪʊʌAIOWYQᵻ".contains(c))
}

/// 一段英文 → 音素串（词之间空格，标点紧跟前一个词）。认不出的词逐个字母念
pub fn phonemize(text: &str, lex: &Lexicon) -> String {
    // 先把数字展开成词
    let mut words: Vec<Token> = Vec::new();
    for t in tokenize(text) {
        match t {
            Token::Number(n) => words.extend(number_words(&n).into_iter().map(Token::Word)),
            other => words.push(other),
        }
    }
    let prons: Vec<Option<String>> = words
        .iter()
        .map(|t| match t {
            Token::Word(w) => Some(lex.word(w).unwrap_or_else(|| spell(w, lex))),
            _ => None,
        })
        .collect();
    let mut out = String::new();
    for (i, t) in words.iter().enumerate() {
        match t {
            Token::Punct(p) => out.push(*p),
            Token::Word(w) => {
                let next = prons[i + 1..].iter().flatten().next();
                let lower = w.to_lowercase();
                let pron = match lower.as_str() {
                    // 冠词按后面的音变读法（misaki 同样处理）
                    "the" => {
                        if next.is_some_and(|n| starts_with_vowel_sound(n)) {
                            "ði".to_string()
                        } else {
                            "ðə".to_string()
                        }
                    }
                    // 冠词 a（句首大写的 A 后面还有词时也是冠词；单独的 A 是字母名，如 Plan A）
                    "a" if w == "a" || next.is_some() => "ɐ".to_string(),
                    _ => prons[i].clone().unwrap_or_default(),
                };
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push_str(&pron);
            }
            Token::Number(_) => {}
        }
    }
    out.trim().to_string()
}

/// 逐个字母念（词典里单个大写字母就是字母名）
fn spell(word: &str, lex: &Lexicon) -> String {
    word.chars()
        .filter(|c| c.is_ascii_alphabetic())
        .filter_map(|c| {
            lex.get(&c.to_ascii_uppercase().to_string())
                .map(str::to_string)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lex() -> Lexicon {
        Lexicon::from_pairs(
            &[
                ("walk", "wˈɔk"),
                ("stop", "stˈɑp"),
                ("make", "mˈAk"),
                ("cat", "kˈæt"),
                ("bus", "bˈʌs"),
                ("dog", "dˈɔɡ"),
                ("want", "wˈɑnt"),
                ("happy", "hˈæpi"),
                ("try", "tɹˈI"),
                ("apple", "ˈæpəl"),
                ("hello", "həlˈO"),
                ("world", "wˈɜɹld"),
                ("one", "wˈʌn"),
                ("two", "tˈu"),
                ("hundred", "hˈʌndɹəd"),
                ("and", "ænd"),
                ("point", "pˈYnt"),
                ("five", "fˈIv"),
                ("X", "ˈɛks"),
                ("Q", "kjˈu"),
            ],
            false,
        )
    }

    #[test]
    fn dictionary_words_and_punctuation() {
        assert_eq!(phonemize("Hello, world!", &lex()), "həlˈO, wˈɜɹld!");
    }

    #[test]
    fn suffixes_follow_the_last_sound() {
        let l = lex();
        assert_eq!(l.word("cats").as_deref(), Some("kˈæts"));
        assert_eq!(l.word("dogs").as_deref(), Some("dˈɔɡz"));
        assert_eq!(l.word("buses").as_deref(), Some("bˈʌsᵻz"));
        assert_eq!(l.word("walked").as_deref(), Some("wˈɔkt"));
        assert_eq!(l.word("wanted").as_deref(), Some("wˈɑntᵻd"));
        assert_eq!(l.word("stopped").as_deref(), Some("stˈɑpt"));
        assert_eq!(l.word("tried").as_deref(), Some("tɹˈId"));
        assert_eq!(l.word("making").as_deref(), Some("mˈAkɪŋ"));
        assert_eq!(l.word("makes").as_deref(), Some("mˈAks"));
        assert_eq!(l.word("stopping").as_deref(), Some("stˈɑpɪŋ"));
        assert_eq!(l.word("happily").as_deref(), Some("hˈæpəli"));
    }

    #[test]
    fn articles_change_before_vowels() {
        assert_eq!(phonemize("the apple", &lex()), "ði ˈæpəl");
        assert_eq!(phonemize("the cat", &lex()), "ðə kˈæt");
        assert_eq!(phonemize("a cat", &lex()), "ɐ kˈæt");
    }

    #[test]
    fn numbers_are_read_as_words() {
        assert_eq!(number_words("105"), ["one", "hundred", "and", "five"]);
        assert_eq!(number_words("2,001"), ["two", "thousand", "one"]);
        assert_eq!(number_words("3.5"), ["three", "point", "five"]);
        assert_eq!(phonemize("1.5", &lex()), "wˈʌn pˈYnt fˈIv");
    }

    #[test]
    fn years_ordinals_money_and_percent() {
        assert_eq!(number_words("1990"), ["nineteen", "ninety"]);
        assert_eq!(number_words("1905"), ["nineteen", "oh", "five"]);
        assert_eq!(number_words("1800"), ["eighteen", "hundred"]);
        assert_eq!(number_words("2024"), ["twenty", "twenty", "four"]);
        assert_eq!(number_words("2005"), ["two", "thousand", "five"]);
        assert_eq!(number_words("1990s"), ["nineteen", "nineties"]);
        assert_eq!(number_words("3rd"), ["third"]);
        assert_eq!(number_words("21st"), ["twenty", "first"]);
        assert_eq!(number_words("20th"), ["twentieth"]);
        assert_eq!(number_words("$5"), ["five", "dollars"]);
        assert_eq!(number_words("$1"), ["one", "dollar"]);
        assert_eq!(
            number_words("$2.50"),
            ["two", "dollars", "and", "fifty", "cents"]
        );
        assert_eq!(number_words("50%"), ["fifty", "percent"]);
        assert_eq!(
            tokenize("in the 1990s, $5 or 50% for the 3rd time"),
            vec![
                Token::Word("in".into()),
                Token::Word("the".into()),
                Token::Number("1990s".into()),
                Token::Punct(','),
                Token::Number("$5".into()),
                Token::Word("or".into()),
                Token::Number("50%".into()),
                Token::Word("for".into()),
                Token::Word("the".into()),
                Token::Number("3rd".into()),
                Token::Word("time".into()),
            ]
        );
    }

    #[test]
    fn a_capital_article_at_the_start_of_a_sentence() {
        let l = Lexicon::from_pairs(&[("A", "ˈA"), ("cat", "kˈæt")], false);
        assert_eq!(phonemize("A cat.", &l), "ɐ kˈæt.");
        assert_eq!(phonemize("A.", &l), "ˈA.");
    }

    #[test]
    fn cmu_fills_gaps_and_unknown_words_are_spelled() {
        // 词典里没有、CMU 有
        let p = lex().word("banana").expect("CMU 里有 banana");
        assert!(p.contains('æ') && p.contains('ˈ'), "{p}");
        // 都没有：逐个字母念
        assert_eq!(phonemize("qx", &lex()), "kjˈu ˈɛks");
    }

    #[test]
    fn contractions_and_hyphens() {
        assert_eq!(
            tokenize("don’t well-known 3.5"),
            vec![
                Token::Word("don't".into()),
                Token::Word("well".into()),
                Token::Word("known".into()),
                Token::Number("3.5".into())
            ]
        );
    }
}
