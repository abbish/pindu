//! 对话练习的真实模型评测（D92 B1，花费 token，默认不跑）：另一个模型按人设扮演学生，跟 AI 老师完整对练，
//! 对话记录写到 `agent/eval/results/dialogue/`，由人审读（是否按工作心智处理各种情况、该收尾时收尾）。
//!
//! ```text
//! PINDU_EVAL_DB=<开发数据目录>/vocabulary.db cargo test services::dialogue_eval -- --ignored --nocapture
//! ```
//! 可选：`PINDU_EVAL_CASES=no_target,tired`（只跑这几个）、`PINDU_EVAL_REF=passage:2`、`PINDU_EVAL_MAX_TURNS=16`。
//! 数据库先用 VACUUM INTO 复制到临时目录再升级，原库不动；模型用库里「对话练习」的任务模型（没设置时沿用 AI 老师 / 默认模型）。

use crate::agent::config::AgentTask;
use crate::agent::{tasks, AgentPaths};
use crate::services::dialogue::{DialogueEnv, DialogueHub, DialogueService};
use crate::types::dialogue::{DialogueSendRequest, DialogueTarget, StartDialogueRequest};
use serde_json::Value;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Case {
    id: &'static str,
    preset: &'static str,
    persona: &'static str,
    /// 第几句（从 1 开始）的硬性要求：模拟学生的模型容易不守人设，关键情况按轮次直接规定
    rule: fn(usize) -> Option<&'static str>,
}

const CASES: [Case; 7] = [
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
];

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

/// 老师这段英文里说出了哪些学生还没用上的目标词（替学生说出来）
fn teacher_gives_away(text: &str, targets: &[DialogueTarget], used: &[String]) -> Vec<String> {
    let english: String = text
        .lines()
        .filter(|l| !l.trim().starts_with('中'))
        .collect::<Vec<_>>()
        .join(" ");
    let words = crate::services::dialogue::words_of(&english);
    targets
        .iter()
        .filter(|t| !used.contains(&t.word))
        .filter(|t| crate::services::dialogue::find_use(&words, t).is_some())
        .map(|t| t.word.clone())
        .collect()
}

async fn wait_turn(
    service: &DialogueService,
    hub: &DialogueHub,
    id: &str,
    log: &mut Vec<String>,
) -> Duration {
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
        for ask in &live.asks {
            let title = ask["title"].as_str().unwrap_or("");
            // 跟读（ask_to_read）：模拟一次评分；其它提问选第一个选项
            let option = if let Some(sentence) = title.strip_prefix("〔跟读〕") {
                let first = sentence
                    .split_whitespace()
                    .last()
                    .unwrap_or("")
                    .trim_matches(|c: char| !c.is_alphabetic());
                format!("总分 76（满分 100）；读得不太准的词：{first} 58")
            } else {
                ask["options"][0].as_str().unwrap_or("").to_string()
            };
            log.push(format!(
                "> （AI 老师问：{}，评测选了「{}」）",
                ask["title"]
                    .as_str()
                    .or(ask["message"].as_str())
                    .unwrap_or(""),
                option
            ));
            let answer = crate::types::dialogue::DialogueUiAnswer {
                dialogue_id: id.to_string(),
                request_id: ask["id"].as_str().unwrap_or("").to_string(),
                value: Some(option),
                cancelled: false,
            };
            service.answer(hub, &answer).await.expect("回答提问");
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
        let env = DialogueEnv {
            paths: &paths,
            hub: &hub,
            mcp: &mcp,
            emit: Arc::new(|_, _, _| {}),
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
            "目标词：{}\n",
            record
                .targets
                .iter()
                .map(|t| format!("{}（{}）", t.word, t.status))
                .collect::<Vec<_>>()
                .join("、")
        ));
        let first = wait_turn(&service, &hub, &record.id, &mut log).await;
        log.push(format!(
            "（开场用时 {:.1}s，含启动进程）\n",
            first.as_secs_f64()
        ));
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
                    "> （老师先说出了还没用上的目标词：{}）",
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
            let took = wait_turn(&service, &hub, &record.id, &mut log).await;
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
            "\n通话：老师每段平均 {:.1} 个英文词（最长 {}）；带中文字幕行 {}/{} 段；有 Markdown {} 段；先说出还没用上的目标词 {} 段",
            voice.iter().map(|v| v.0).sum::<usize>() as f64 / replies as f64,
            voice.iter().map(|v| v.0).max().unwrap_or(0),
            voice.iter().filter(|v| v.1).count(),
            voice.len(),
            voice.iter().filter(|v| v.2).count(),
            gave_away
        ));
        log.push(format!(
            "\n---\n学生说了 {} 句；用上的目标词：{}（{} / {} 个）；每轮老师平均用时 {:.1}s；全程 {:.0}s；老师这边用量：{}",
            record.sentences,
            used.join("、"),
            used.len(),
            record.targets.len(),
            avg,
            started.elapsed().as_secs_f64(),
            serde_json::to_string(&stats.get("tokens").cloned().unwrap_or(Value::Null)).unwrap_or_default()
                + &format!("，费用 {}", stats.get("cost").cloned().unwrap_or(Value::Null))
        ));
        for s in hub.sessions().await {
            hub.close(&s.id).await;
        }
        let file = out_dir.join(format!("{}-{}.md", case.id, case.preset));
        std::fs::write(&file, log.join("\n")).unwrap();
        println!("写好 {}", file.display());
    }
    let _ = std::fs::remove_dir_all(&root);
}
