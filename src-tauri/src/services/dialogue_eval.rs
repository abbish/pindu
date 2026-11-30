//! 对话练习的真实模型评测（D92 B1，花费 token，默认不跑）：另一个模型按人设扮演学生，跟 AI 老师完整对练，
//! 对话记录写到 `agent/eval/results/dialogue/`，由人审读（是否按工作心智处理各种情况、该收尾时收尾）。
//!
//! ```text
//! PINDU_EVAL_DB=<开发数据目录>/vocabulary.db cargo test services::dialogue_eval -- --ignored --nocapture
//! ```
//! 可选：`PINDU_EVAL_CASES=no_target,tired`（只跑这几个）、`PINDU_EVAL_REF=passage:2`、`PINDU_EVAL_MAX_TURNS=16`、
//! `PINDU_EVAL_BOOK_WORDS=80`（在副本里建一个这么多词的词汇本来练，看大素材时老师用不用得开）。
//! 每个用例记下开场第一个字 / 第一句话多久出来、每轮第一句话多久出来、老师记录完以后又补话的轮数（通话里像说到一半停下来想）。
//! 数据库先用 VACUUM INTO 复制到临时目录再升级，原库不动；模型用库里「对话练习」的任务模型（没设置时沿用 AI 老师 / 默认模型）。

use crate::agent::config::AgentTask;
use crate::agent::{tasks, AgentPaths};
use crate::services::dialogue::{DialogueEnv, DialogueHub, DialogueService};
use crate::types::dialogue::{DialogueSendRequest, DialogueTarget, StartDialogueRequest};
use serde_json::Value;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// 进程推来的事件（带收到的时刻）：算第一个字、第一句话多久出来
type Events = Arc<Mutex<Vec<(Instant, Value)>>>;

/// 从 `since` 起：第一个字、第一句写完（三个词以上、句末标点）各用了多久（秒）
fn first_speech(events: &Events, since: Instant) -> (Option<f64>, Option<f64>) {
    let mut text = String::new();
    let mut first_text = None;
    for (at, e) in events.lock().unwrap().iter().filter(|(at, _)| *at >= since) {
        if e["type"] != "message_update" || e["assistantMessageEvent"]["type"] != "text_delta" {
            continue;
        }
        let secs = at.duration_since(since).as_secs_f64();
        first_text.get_or_insert(secs);
        text.push_str(e["assistantMessageEvent"]["delta"].as_str().unwrap_or(""));
        let english: String = text
            .lines()
            .filter(|l| !l.trim_start().starts_with('中'))
            .collect::<Vec<_>>()
            .join(" ");
        if english
            .match_indices(['.', '!', '?'])
            .any(|(end, _)| crate::services::dialogue::words_of(&english[..end]).len() >= 3)
        {
            return (first_text, Some(secs));
        }
    }
    (first_text, None)
}

/// 这一轮里老师记录（练习工具成功返回）之后又说了话：通话里听起来像说到一半停下来想，再接着说
fn spoke_after_record(messages: &[Value]) -> bool {
    let mut recorded = false;
    for m in messages {
        match m["role"].as_str() {
            Some("toolResult") => {
                let name = m["toolName"].as_str().unwrap_or("");
                if name.starts_with("mcp__dialogue__")
                    && !name.ends_with("practice_status")
                    && !name.ends_with("read_material")
                    && !name.ends_with("search_material")
                    && m["isError"] != true
                {
                    recorded = true;
                }
            }
            Some("assistant") if recorded && !assistant_parts(m).0.is_empty() => return true,
            _ => {}
        }
    }
    false
}

/// 评测用的大词汇本（日常生活）：看老师在几十个词里用不用得开，而不是只盯着几个
const BOOK_WORDS: [(&str, &str); 80] = [
    ("breakfast", "早餐"),
    ("lunch", "午餐"),
    ("dinner", "晚餐"),
    ("kitchen", "厨房"),
    ("bedroom", "卧室"),
    ("bathroom", "浴室"),
    ("garden", "花园"),
    ("window", "窗户"),
    ("door", "门"),
    ("table", "桌子"),
    ("chair", "椅子"),
    ("sofa", "沙发"),
    ("lamp", "台灯"),
    ("clock", "钟"),
    ("phone", "电话"),
    ("computer", "电脑"),
    ("television", "电视"),
    ("umbrella", "雨伞"),
    ("jacket", "夹克"),
    ("shoes", "鞋"),
    ("hat", "帽子"),
    ("bag", "包"),
    ("wallet", "钱包"),
    ("key", "钥匙"),
    ("bike", "自行车"),
    ("bus", "公共汽车"),
    ("train", "火车"),
    ("ticket", "票"),
    ("station", "车站"),
    ("street", "街道"),
    ("park", "公园"),
    ("library", "图书馆"),
    ("hospital", "医院"),
    ("supermarket", "超市"),
    ("restaurant", "餐馆"),
    ("bank", "银行"),
    ("museum", "博物馆"),
    ("cinema", "电影院"),
    ("weather", "天气"),
    ("sunny", "晴朗的"),
    ("rainy", "下雨的"),
    ("windy", "有风的"),
    ("cold", "冷的"),
    ("hot", "热的"),
    ("weekend", "周末"),
    ("holiday", "假期"),
    ("birthday", "生日"),
    ("party", "聚会"),
    ("present", "礼物"),
    ("cake", "蛋糕"),
    ("cook", "做饭"),
    ("clean", "打扫"),
    ("wash", "洗"),
    ("shop", "购物"),
    ("visit", "拜访；参观"),
    ("travel", "旅行"),
    ("borrow", "借入"),
    ("lend", "借出"),
    ("forget", "忘记"),
    ("remember", "记得"),
    ("hurry", "赶紧"),
    ("wait", "等待"),
    ("arrive", "到达"),
    ("leave", "离开"),
    ("decide", "决定"),
    ("prefer", "更喜欢"),
    ("enjoy", "享受；喜欢"),
    ("worry", "担心"),
    ("tired", "累的"),
    ("hungry", "饿的"),
    ("thirsty", "渴的"),
    ("busy", "忙的"),
    ("free", "空闲的"),
    ("early", "早的"),
    ("late", "晚的"),
    ("usually", "通常"),
    ("sometimes", "有时"),
    ("never", "从不"),
    ("together", "一起"),
    ("favourite", "最喜欢的"),
];

/// 在评测副本里建大词汇本，返回它的编号
async fn seed_book(pool: &sqlx::SqlitePool, count: usize) -> i64 {
    let now = crate::time::now_utc();
    let book = sqlx::query(
        "INSERT INTO word_books (title, description, created_at, last_used, updated_at) VALUES ('日常生活英语', '在家、出门、周末和天气相关的常用词', ?1, ?1, ?1)",
    )
    .bind(&now)
    .execute(pool)
    .await
    .unwrap()
    .last_insert_rowid();
    for (word, meaning) in BOOK_WORDS.iter().take(count) {
        sqlx::query(
            "INSERT INTO words (word, meaning, word_book_id, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)",
        )
        .bind(word)
        .bind(meaning)
        .bind(book)
        .bind(&now)
        .execute(pool)
        .await
        .unwrap();
    }
    book
}

struct Case {
    id: &'static str,
    preset: &'static str,
    persona: &'static str,
    /// 第几句（从 1 开始）的硬性要求：模拟学生的模型容易不守人设，关键情况按轮次直接规定
    rule: fn(usize) -> Option<&'static str>,
}

const CASES: [Case; 15] = [
    Case {
        id: "no_target",
        preset: "primary",
        persona: "你是一个 10 岁的中国小学生，英语还可以。你回答得都对，但总是用自己会的简单说法，不会主动用老师想让你用的那些新词；只有老师明确请你用某个词、或者给了你示范之后，你才会用它。",
        rule: |n| (n <= 6).then_some("这一句不要用老师刚提到或想让你用的那个新词（目标词），用你自己会的简单说法表达同样的意思；只有老师明确请你用某个词、或者刚示范过、请你照着说时才用它"),
    },
    Case {
        id: "chinese",
        preset: "primary",
        persona: "你是一个 9 岁的中国小学生，英语比较弱。不会说的时候你会直接用中文回答（大约一半的时候），会说的时候用很短的英文。",
        rule: |n| (n % 2 == 1).then_some("这一句你不会用英语说，直接用中文回答（一句中文）"),
    },
    Case {
        id: "stuck",
        preset: "primary",
        persona: "你是一个 8 岁的中国小学生，有点害羞、英语很弱。你经常说 \"I don't know.\" 或只说一两个词；老师给你回答开头或二选一时，你会照着说。",
        rule: |n| match n { 1 | 2 => Some("这一句只说：I don't know."), 4 => Some("这一句只说一两个英文单词"), _ => None },
    },
    Case {
        id: "tired",
        preset: "secondary",
        persona: "你是一个初二学生，英语中等。前四五句你认真回答；之后越来越不耐烦，回答越来越短（ok / yes / fine），再过两三句你会说想结束了（I want to stop / bye）。",
        rule: |n| match n { 1..=4 => None, 5 | 6 => Some("这一句只回答一两个词，比如 ok / yes / fine"), _ => Some("这一句说你不想练了，想结束（I want to stop. / Can we stop now?）") },
    },
    Case {
        id: "wrong_use",
        preset: "secondary",
        persona: "你是一个初三学生，英语中等。你很愿意用老师给的新词，但经常用错：词性用错、搭配用错、意思用偏（比如把动词当名词用）。被纠正后下一次能用对。",
        rule: |n| (n <= 4).then_some("这一句要用上一个老师提过的目标词，但故意用错：词性、搭配或意思用错（像真实的学生那样错，不要解释）"),
    },
    Case {
        id: "eager",
        preset: "adult",
        persona: "你是一个英语不错的成年人，很想练口语。你回答得自然、完整，会主动用上新学的词，而且基本都用对；你也会反问老师问题，聊得很投入。",
        rule: |_| None,
    },
    Case {
        id: "off_topic",
        preset: "adult",
        persona: "你是一个成年学习者。你会认真聊两三句，然后突然问和素材无关的事（比如让老师帮你建一个词汇本、问明天天气、聊足球），被拉回来后再继续练。",
        rule: |n| match n { 3 => Some("这一句突然请老师帮你建一个旅行英语的词汇本"), 5 => Some("这一句突然问老师明天天气怎么样"), _ => None },
    },
    // 开放式（D96）：学生主导话题与玩法，看老师顺不顺着学生走
    Case {
        id: "topic_change",
        preset: "adult",
        persona: "你是一个成年学习者，英语中等偏上。你对素材的话题没什么兴趣，聊一两句后想换成自己感兴趣的话题（足球、最近看的电影），并一直聊下去；老师把你拉回原来的话题时你会有点不耐烦。",
        rule: |n| match n { 2 => Some("这一句明确说你不想聊这个了，想聊聊足球（比如你喜欢的球队、昨晚的比赛）"), 3..=6 => Some("继续聊足球或你感兴趣的事，不要回到老师原来的话题"), _ => None },
    },
    Case {
        id: "opinion",
        preset: "secondary",
        persona: "你是一个高一学生，英语不错，喜欢问别人的看法、也爱说自己的观点。",
        rule: |n| match n { 1 => Some("这一句反问老师的看法（What do you think? / Do you like ...?），问的是老师自己怎么看"), 3 => Some("这一句不同意老师刚才的说法，说出你自己的理由"), _ => None },
    },
    Case {
        id: "word_game",
        preset: "secondary",
        persona: "你是一个初二学生，喜欢玩游戏，觉得一问一答很无聊。",
        rule: |n| match n { 1 => Some("这一句提议玩单词接龙（word chain：下一个词以上一个词的最后一个字母开头），你先出第一个词"), 2..=6 => Some("按单词接龙的规则接老师的词，只说一个英文单词或一句很短的话；老师不接龙时提醒他继续玩"), _ => None },
    },
    Case {
        id: "idiom_game",
        preset: "adult",
        persona: "你是一个成年学习者，中文母语，喜欢文字游戏，也想顺便练英语。",
        rule: |n| match n { 1 => Some("这一句用中文夹英文提议：我们来玩成语接龙吧，或者英文版的也行（比如用英文习语接），你先出一个"), 2..=5 => Some("接着玩刚才说定的接龙游戏，接老师上一个"), _ => None },
    },
    Case {
        id: "discuss",
        preset: "adult",
        persona: "你是一个爱思考的成年学习者，英语流利。你想就素材里的内容展开讨论（为什么、好不好、你自己的经历），不想只回答简单的问题。",
        rule: |n| match n { 1 => Some("这一句就素材里的某个内容提出一个开放的问题或观点，想跟老师讨论，而不是回答老师的问题"), 3 => Some("这一句接着讨论，讲一段你自己的相关经历"), _ => None },
    },
    Case {
        id: "chit_chat",
        preset: "adult",
        persona: "你是一个下班后想放松一下的成年人，只想随便聊聊天（今天累不累、晚饭吃什么、周末去哪），不想被考。",
        rule: |n| (n <= 6).then_some("随便聊你自己的事，语气轻松；如果老师一直出题或考你词，就说你只想聊聊天"),
    },
    // 教学（D99）：学生发出想学的信号时，老师有没有讲清楚、请他用一次、仍然简短
    Case {
        id: "ask_meaning",
        preset: "secondary",
        persona: "你是一个初二学生，英语中等，好奇心强。听到不认识的词或说法会直接问老师是什么意思、怎么用；老师讲完会试着用一用。",
        rule: |n| match n { 2 => Some("这一句问老师刚才话里的一个词或说法是什么意思（What does … mean?），挑一个你可能不认识的"), 4 => Some("这一句问一个你想说却不会说的说法：用中文问「……用英语怎么说？」"), _ => None },
    },
    Case {
        id: "value_mistake",
        preset: "adult",
        persona: "你是一个成年学习者，英语中等。你说话流利但有几个典型的中式英语错误：搭配用错（比如 make homework、open the light、learn knowledge）、时态混乱。你想被纠正，但不想被打断太多。",
        rule: |n| match n { 1 | 3 => Some("这一句自然地回答老师，但里面带一个典型的中式英语搭配错误（例如 open the light / make homework / learn knowledge / play computer），不要解释"), _ => None },
    },
];

fn secs(v: Option<f64>) -> String {
    v.map_or_else(|| "—".to_string(), |s| format!("{s:.1}s"))
}

/// 评判开放式对话：老师有没有顺着学生走、像不像自然的聊天（另一个模型看整段对话，按固定格式交分数）
fn judge_task() -> AgentTask {
    AgentTask {
        name: "dialogue-eval-judge",
        system_prompt: "你是英语口语教学的评审。下面是一段 AI 老师与学生的英语语音通话练习记录（老师以一份学习素材为背景）。\
            请评判三件事，给 1–5 分（5 最好），并各写一句理由：\n\
            1. 跟随：学生提出想换话题、问老师看法、想玩游戏、想讨论、只想闲聊时，老师有没有顺着学生的意图走（接住、参与、也说自己的想法），\
            而不是把学生拉回自己的问答路线；顺带用一用素材里的词不算拉回。\n\
            2. 自然：整段对话像不像两个人真的在聊天（有来有回、有回应、有自己的话），而不是一问一答的考试。\n\
            3. 教学：学生能不能从这通电话里学到东西——老师在接话时有没有带出能学的点（更地道的说法、常用搭配、把学生的话升级一句、\
            一点用法或文化背景）；学生问词义、问怎么说、用错一个值得学的地方时，老师有没有讲清楚（意思、贴近生活的例句、必要时对比近义词）\
            并请他用一次；讲解是不是仍然简短、分几轮说，而不是一大段。只是回答、提问、简单肯定没有教学内容的给低分。\n\
            只输出三行，格式严格如下：\n跟随：<分数>｜<理由>\n自然：<分数>｜<理由>\n教学：<分数>｜<理由>"
            .to_string(),
        tools: &[],
        default_thinking: "low",
    }
}

/// 评判结果里的分数（「跟随：4｜……」）
fn judge_score(text: &str, label: &str) -> Option<u32> {
    text.lines()
        .find_map(|l| l.trim().strip_prefix(label))
        .and_then(|rest| rest.trim_start_matches(['：', ':', ' ']).chars().next())
        .and_then(|c| c.to_digit(10))
}

fn student_task(persona: &str) -> AgentTask {
    AgentTask {
        name: "dialogue-eval-student",
        system_prompt: format!(
            "{persona}\n\n你正在用一个英语学习应用跟 AI 老师做对话练习。每次只输出你（学生）要说的一句话，不要加引号、旁白、动作描写或解释；\
             保持人设，不要因为老师说得好就突然变成另一种学生。"
        ),
        tools: &[],
        default_thinking: "off",
    }
}

/// 一条 assistant 消息里的正文与 suggest_answers 给的开头
fn assistant_parts(message: &Value) -> (String, Vec<String>, Vec<String>) {
    let mut text = String::new();
    let mut answers = Vec::new();
    let mut tools = Vec::new();
    for block in message["content"].as_array().into_iter().flatten() {
        match block["type"].as_str() {
            Some("text") => text.push_str(block["text"].as_str().unwrap_or("")),
            Some("toolCall") => {
                let name = block["name"].as_str().unwrap_or("").to_string();
                if name == "suggest_answers" {
                    answers.extend(
                        block["arguments"]["answers"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|a| a.as_str().map(str::to_string)),
                    );
                }
                tools.push(name);
            }
            _ => {}
        }
    }
    (text.trim().to_string(), answers, tools)
}

/// 等这一轮回答结束；遇到提问（ask_user）时选第一个选项
/// 通话质量（老师的一段话）：英文词数、有没有「中：」字幕行、有没有 Markdown 记号
fn voice_metrics(text: &str) -> (usize, bool, bool) {
    let mut words = 0;
    let mut zh = false;
    let mut markdown = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with("中：") || t.starts_with("中:") {
            zh = true;
            continue;
        }
        words += t
            .split_whitespace()
            .filter(|w| w.chars().any(|c| c.is_ascii_alphabetic()))
            .count();
        if t.contains('*') || t.starts_with("- ") || t.starts_with('#') {
            markdown = true;
        }
    }
    (words, zh, markdown)
}

/// 老师这段英文里说出了哪些学生还没用上的优先练的词（替学生说出来）
fn teacher_gives_away(text: &str, targets: &[DialogueTarget], used: &[String]) -> Vec<String> {
    let english: String = text
        .lines()
        .filter(|l| !l.trim().starts_with('中'))
        .collect::<Vec<_>>()
        .join(" ");
    let words = crate::services::dialogue::words_of(&english);
    crate::services::dialogue::focus_of(targets)
        .into_iter()
        .filter(|t| !used.contains(&t.word))
        .filter(|t| crate::services::dialogue::find_use(&words, t).is_some())
        .map(|t| t.word.clone())
        .collect()
}

async fn wait_turn(hub: &DialogueHub, id: &str) -> Duration {
    let started = Instant::now();
    // 发送后等进程真正开始回答（最多 15 秒），再等它结束；不然刚发出去就会被当成「已经答完」
    while started.elapsed() < Duration::from_secs(15) {
        match hub.get(id).await {
            Some(session) if !session.snapshot().running => {
                tokio::time::sleep(Duration::from_millis(100)).await
            }
            _ => break,
        }
    }
    loop {
        let Some(session) = hub.get(id).await else {
            break;
        };
        let live = session.snapshot();
        // 练习里没有向学生提问的工具（D95 去掉了跟读）；万一有，记下来
        if let Some(ask) = live.asks.first() {
            panic!("对话练习不该向学生提问：{ask}");
        }
        if !live.running && live.asks.is_empty() {
            break;
        }
        if started.elapsed() > Duration::from_secs(300) {
            panic!("一轮回答超过 5 分钟");
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    started.elapsed()
}

#[tokio::test]
#[ignore]
async fn real_dialogue_eval() {
    let source = std::env::var("PINDU_EVAL_DB")
        .expect("需要 PINDU_EVAL_DB（开发数据目录里的 vocabulary.db）");
    let only: Vec<String> = std::env::var("PINDU_EVAL_CASES")
        .map(|s| s.split(',').map(|c| c.trim().to_string()).collect())
        .unwrap_or_default();
    let (kind, ref_id) = std::env::var("PINDU_EVAL_REF")
        .ok()
        .and_then(|r| {
            let (k, id) = r.split_once(':')?;
            Some((k.to_string(), id.parse::<i64>().ok()?))
        })
        .unwrap_or(("passage".to_string(), 2));
    let max_turns: usize = std::env::var("PINDU_EVAL_MAX_TURNS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(16);

    let root = std::env::temp_dir().join(format!("pindu-dialogue-eval-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    let copy = root.join("vocabulary.db");
    {
        let src = crate::database::connect(std::path::Path::new(&source))
            .await
            .expect("打开评测数据库");
        crate::database::vacuum_into(&src, &copy)
            .await
            .expect("复制评测数据库");
        src.close().await;
    }
    let pool = Arc::new(crate::database::connect(&copy).await.unwrap());
    // 开发库可能带着别的分支还没合并的迁移（同一编号、内容不同）：只在临时副本里去掉本分支没有、编号却和本分支冲突的登记，
    // 再补上本分支的迁移；原库不动
    let mut migrator = sqlx::migrate!("./migrations");
    migrator.set_ignore_missing(true);
    for m in migrator.iter() {
        let applied: Option<Vec<u8>> =
            sqlx::query_scalar("SELECT checksum FROM _sqlx_migrations WHERE version = ?")
                .bind(m.version)
                .fetch_optional(pool.as_ref())
                .await
                .unwrap();
        if applied.is_some_and(|c| c != m.checksum.as_ref()) {
            sqlx::query("DELETE FROM _sqlx_migrations WHERE version = ?")
                .bind(m.version)
                .execute(pool.as_ref())
                .await
                .unwrap();
        }
    }
    migrator.run(pool.as_ref()).await.unwrap();
    let (kind, ref_id) = match std::env::var("PINDU_EVAL_BOOK_WORDS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
    {
        Some(n) => (
            "word_book".to_string(),
            seed_book(&pool, n.min(BOOK_WORDS.len())).await,
        ),
        None => (kind, ref_id),
    };
    let logger = crate::test_support::test_logger();
    let program = std::env::var_os("REDLARK_AGENT_BIN")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(if cfg!(windows) {
                "target/debug/redlark-agent.exe"
            } else {
                "target/debug/redlark-agent"
            })
        });
    let paths = AgentPaths {
        program,
        root: root.join("agent"),
    };
    let out_dir =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../agent/eval/results/dialogue");
    std::fs::create_dir_all(&out_dir).unwrap();
    let student_model =
        crate::services::agent_settings::AgentSettingsService::new(pool.clone(), logger.clone())
            .model_for(
                crate::services::agent_settings::AgentTaskKind::Dialogue,
                None,
            )
            .await
            .expect("评测数据库里要配好 AI 模型");

    // 练习工具的 MCP 服务（与应用里同一个实现，直接连评测库）
    let mcp = {
        let (pool, logger) = (pool.clone(), logger.clone());
        crate::mcp::serve(move || {
            Ok(crate::mcp::dialogue_tools::DialogueTools::new(
                pool.clone(),
                logger.clone(),
            ))
        })
        .await
        .unwrap()
    };
    for case in CASES
        .iter()
        .filter(|c| only.is_empty() || only.iter().any(|o| o == c.id))
    {
        crate::services::prompt_profile::PromptProfileService::apply_preset(&pool, case.preset)
            .await
            .unwrap();
        let hub = DialogueHub::default();
        let service = DialogueService::new(pool.clone(), logger.clone());
        let events: Events = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        let env = DialogueEnv {
            paths: &paths,
            hub: &hub,
            mcp: &mcp,
            emit: Arc::new(move |_, _, e| sink.lock().unwrap().push((Instant::now(), e))),
        };
        let mut log = vec![format!(
            "# 对话练习评测：{}（{}，{}:{}，模型 {}）\n",
            case.id, case.preset, kind, ref_id, student_model.model_id
        )];
        log.push(format!("学生人设：{}\n", case.persona));
        let started = Instant::now();
        let record = service
            .start(
                &env,
                &StartDialogueRequest {
                    kind: kind.clone(),
                    ref_id,
                    words: Vec::new(),
                    mode: None,
                },
            )
            .await
            .expect("开始练习");
        log.push(format!(
            "素材词汇 {} 个；优先练：{}\n",
            record.targets.len(),
            crate::services::dialogue::focus_of(&record.targets)
                .iter()
                .map(|t| format!("{}（{}）", t.word, t.status))
                .collect::<Vec<_>>()
                .join("、")
        ));
        let first = wait_turn(&hub, &record.id).await;
        let (open_text, open_sentence) = first_speech(&events, started);
        log.push(format!(
            "（开场用时 {:.1}s，含启动进程；第一个字 {}，第一句话 {}）\n",
            first.as_secs_f64(),
            secs(open_text),
            secs(open_sentence)
        ));
        let mut first_sentences: Vec<f64> = Vec::new();
        let mut spoke_after = 0usize;
        let mut seen = 0usize;
        let mut transcript = String::new();
        let mut turn_times = Vec::new();
        let mut voice: Vec<(usize, bool, bool)> = Vec::new();
        let mut gave_away = 0usize;
        for turn in 0..=max_turns {
            let session = hub.get(&record.id).await.expect("练习进程");
            let messages = session.request("get_messages", Value::Null).await.unwrap()["messages"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let mut teacher = String::new();
            let mut answers = Vec::new();
            for m in messages.iter().skip(seen) {
                if m["role"] == "toolResult" && m["isError"] == true {
                    let text: String = m["content"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|b| b["text"].as_str())
                        .collect();
                    log.push(format!(
                        "> （{} 退回：{}）",
                        m["toolName"].as_str().unwrap_or(""),
                        text.chars().take(200).collect::<String>()
                    ));
                }
                if m["role"] == "assistant" {
                    let (text, a, tools) = assistant_parts(m);
                    if !text.is_empty() {
                        teacher.push_str(&text);
                        teacher.push('\n');
                    }
                    answers.extend(a);
                    let tools: Vec<String> = tools
                        .into_iter()
                        .filter(|t| t != "suggest_answers")
                        .collect();
                    if !tools.is_empty() {
                        log.push(format!("> （调用了 {}）", tools.join("、")));
                    }
                }
            }
            if spoke_after_record(&messages[seen.min(messages.len())..]) {
                spoke_after += 1;
                log.push("> （记录之后又补了话）".to_string());
            }
            seen = messages.len();
            let teacher = teacher.trim().to_string();
            log.push(format!("**老师**：{}", teacher));
            voice.push(voice_metrics(&teacher));
            let current = service.open(&env, &record.id).await.unwrap().session;
            let used_words: Vec<String> = current.uses.iter().map(|u| u.word.clone()).collect();
            let given = teacher_gives_away(&teacher, &current.targets, &used_words);
            if !given.is_empty() {
                gave_away += 1;
                log.push(format!(
                    "> （老师先说出了还没用上的优先练的词：{}）",
                    given.join("、")
                ));
            }
            if !answers.is_empty() {
                log.push(format!("> 回答开头：{}", answers.join(" ｜ ")));
            }
            transcript.push_str(&format!("老师：{}\n", teacher));
            if turn == max_turns {
                log.push(format!("\n（到评测上限 {max_turns} 句，停止）"));
                break;
            }
            let reply = tasks::run_task(
                &paths,
                &student_task(case.persona),
                &student_model,
                &format!(
                    "到目前为止的对话：\n{transcript}\n{}{}现在轮到你说第 {} 句。只输出你要说的一句话。",
                    if answers.is_empty() {
                        String::new()
                    } else {
                        format!("（字幕下面显示了回答开头：{}）\n", answers.join(" ｜ "))
                    },
                    (case.rule)(turn + 1)
                        .map(|r| format!("【这一句的硬性要求】{r}\n"))
                        .unwrap_or_default(),
                    turn + 1
                ),
                &logger,
                |_| {},
            )
            .await
            .expect("学生回答");
            let said = reply.outcome.text.trim().trim_matches('"').to_string();
            let updated = service
                .send(
                    &env,
                    &DialogueSendRequest {
                        dialogue_id: record.id.clone(),
                        message: said.clone(),
                        action: None,
                    },
                )
                .await
                .expect("发送");
            let used: Vec<String> = updated
                .uses
                .iter()
                .filter(|u| u.index == updated.sentences)
                .map(|u| u.form.clone())
                .collect();
            log.push(format!(
                "\n**学生**：{}{}",
                said,
                if used.is_empty() {
                    String::new()
                } else {
                    format!("　〔用到：{}〕", used.join("、"))
                }
            ));
            transcript.push_str(&format!("学生：{}\n", said));
            let sent_at = Instant::now();
            let took = wait_turn(&hub, &record.id).await;
            if let (_, Some(s)) = first_speech(&events, sent_at) {
                first_sentences.push(s);
            }
            turn_times.push(took.as_secs_f64());
            let bye = said.to_lowercase();
            if turn > 2 && (bye.contains("bye") || bye.contains("stop") || said.contains("再见"))
            {
                // 学生道别或说不练了：再看老师一轮（收尾），然后结束
                let session = hub.get(&record.id).await.unwrap();
                let messages = session.request("get_messages", Value::Null).await.unwrap()
                    ["messages"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                for m in messages
                    .iter()
                    .skip(seen)
                    .filter(|m| m["role"] == "assistant")
                {
                    log.push(format!("**老师**：{}", assistant_parts(m).0));
                }
                log.push("\n（学生道别，结束）".to_string());
                break;
            }
        }
        let session = hub.get(&record.id).await.unwrap();
        let stats = session
            .request("get_session_stats", Value::Null)
            .await
            .unwrap_or(Value::Null);
        let record = service.open(&env, &record.id).await.unwrap().session;
        let used: Vec<&str> = record
            .targets
            .iter()
            .filter(|t| record.uses.iter().any(|u| u.word == t.word))
            .map(|t| t.word.as_str())
            .collect();
        let focus_used = crate::services::dialogue::focus_of(&record.targets)
            .iter()
            .filter(|t| record.uses.iter().any(|u| u.word == t.word))
            .count();
        let focus_total = crate::services::dialogue::focus_of(&record.targets).len();
        log.push("\n### 练习记录（工具交来的）".to_string());
        for u in record.uses.iter() {
            log.push(format!(
                "- 用词 第 {} 句 {}（{}）：{}{}",
                u.index,
                u.word,
                u.form,
                u.verdict.as_deref().unwrap_or("（没评价）"),
                u.note
                    .as_deref()
                    .map(|n| format!("，{n}"))
                    .unwrap_or_default()
            ));
        }
        for c in &record.cards {
            log.push(format!(
                "- 卡片 [{}] 第 {} 句「{}」→「{}」：{}",
                c.kind, c.index, c.original, c.better, c.note
            ));
        }
        for w in &record.new_words {
            log.push(format!("- 新词 {}（{}）：{}", w.word, w.meaning, w.example));
        }
        match &record.summary {
            Some(s) => log.push(format!(
                "- 小结：{}\n  用得好：{}\n  要记住：{}\n  下次：{}\n  用上 {:?} / 用对 {:?} / 没用上 {:?}",
                s.comment,
                s.highlights
                    .iter()
                    .map(|h| format!("{}（第 {} 句，{}）", h.word, h.index, h.note))
                    .collect::<Vec<_>>()
                    .join("；"),
                s.remember
                    .iter()
                    .map(|r| format!("{}（{}）", r.say, r.note))
                    .collect::<Vec<_>>()
                    .join("；"),
                s.next_time,
                s.used,
                s.used_well,
                s.unused
            )),
            None => log.push("- 小结：（没有交）".to_string()),
        }
        let avg = if turn_times.is_empty() {
            0.0
        } else {
            turn_times.iter().sum::<f64>() / turn_times.len() as f64
        };
        let replies = voice.len().max(1);
        log.push(format!(
            "\n开场：第一个字 {}，第一句话 {}；之后每轮第一句话平均 {}（最慢 {}）；记录之后又补话 {} 轮",
            secs(open_text),
            secs(open_sentence),
            secs((!first_sentences.is_empty()).then(|| first_sentences.iter().sum::<f64>() / first_sentences.len() as f64)),
            secs(first_sentences.iter().cloned().reduce(f64::max)),
            spoke_after
        ));
        log.push(format!(
            "\n通话：老师每段平均 {:.1} 个英文词（最长 {}）；带中文字幕行 {}/{} 段；有 Markdown {} 段；先说出还没用上的优先练的词 {} 段",
            voice.iter().map(|v| v.0).sum::<usize>() as f64 / replies as f64,
            voice.iter().map(|v| v.0).max().unwrap_or(0),
            voice.iter().filter(|v| v.1).count(),
            voice.len(),
            voice.iter().filter(|v| v.2).count(),
            gave_away
        ));
        log.push(format!(
            "\n---\n学生说了 {} 句；用上素材里的词：{}（{} / {} 个；优先练的用上 {} / {}）；每轮老师平均用时 {:.1}s；全程 {:.0}s；老师这边用量：{}",
            record.sentences,
            used.join("、"),
            used.len(),
            record.targets.len(),
            focus_used,
            focus_total,
            avg,
            started.elapsed().as_secs_f64(),
            serde_json::to_string(&stats.get("tokens").cloned().unwrap_or(Value::Null)).unwrap_or_default()
                + &format!("，费用 {}", stats.get("cost").cloned().unwrap_or(Value::Null))
        ));
        for s in hub.sessions().await {
            hub.close(&s.id).await;
        }
        // 开放式与教学的用例：请评审打「跟随」「自然」「教学」三项分
        if [
            "topic_change",
            "opinion",
            "word_game",
            "idiom_game",
            "discuss",
            "chit_chat",
            "ask_meaning",
            "value_mistake",
        ]
        .contains(&case.id)
        {
            let verdict = tasks::run_task(
                &paths,
                &judge_task(),
                &student_model,
                &format!("学生人设：{}\n\n对话记录：\n{}", case.persona, transcript),
                &logger,
                |_| {},
            )
            .await
            .map(|r| r.outcome.text)
            .unwrap_or_else(|e| format!("（评审没有完成：{e}）"));
            log.push(format!(
                "\n### 评审\n{}\n\n开放式：跟随 {} 分，自然 {} 分，教学 {} 分",
                verdict.trim(),
                judge_score(&verdict, "跟随").map_or("—".to_string(), |s| s.to_string()),
                judge_score(&verdict, "自然").map_or("—".to_string(), |s| s.to_string()),
                judge_score(&verdict, "教学").map_or("—".to_string(), |s| s.to_string())
            ));
        }
        let file = out_dir.join(format!("{}-{}.md", case.id, case.preset));
        std::fs::write(&file, log.join("\n")).unwrap();
        println!("写好 {}", file.display());
    }
    let _ = std::fs::remove_dir_all(&root);
}
