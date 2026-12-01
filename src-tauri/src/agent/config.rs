//! 模型配置 + 任务定义 → sidecar 启动参数（docs/agent-harness/DESIGN.md §3–§4）。
//!
//! 密钥只出现在子进程环境变量 `REDLARK_KEY_<provider_id>` 中；写入磁盘的配置文件只含变量名。

use super::session::AgentLaunch;
use crate::error::{AppError, AppResult};
use crate::types::ai_model::{AIModelConfig, AIProvider};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// pi 支持的思考档
pub const THINKING_LEVELS: [&str; 7] = ["off", "minimal", "low", "medium", "high", "xhigh", "max"];

/// 一个 agent 任务的固定部分：提示词、工具白名单、默认思考档
#[derive(Debug, Clone)]
pub struct AgentTask {
    /// 用于日志与运行目录命名
    pub name: &'static str,
    pub system_prompt: String,
    /// 本任务开放的工具（白名单；pi 内置工具一律不在其中）
    pub tools: &'static [&'static str],
    /// 模型未设置思考档时使用
    pub default_thinking: &'static str,
}

/// 会话持久化方式
#[derive(Debug, Clone)]
pub enum SessionMode {
    /// 一次性任务：不落盘
    Ephemeral,
    /// AI 老师的对话：pi 把会话存在 `dir`；`resume` 时接着聊这个会话，否则用 `id` 开新会话
    Persistent {
        dir: PathBuf,
        id: String,
        resume: bool,
    },
}

/// 需要读写文件的任务（如素材阅读）的运行环境：工作目录（工具只能访问这里）、显式加载的 skills、额外环境变量
#[derive(Debug, Clone, Default)]
pub struct TaskWorkspace {
    pub dir: PathBuf,
    /// skill 目录（含 SKILL.md）；启动参数仍带 -ns，不会加载其它来源的 skills
    pub skills: Vec<PathBuf>,
    pub env: Vec<(String, String)>,
}

/// sidecar 可执行文件与应用数据目录
#[derive(Debug, Clone)]
pub struct AgentPaths {
    pub program: PathBuf,
    /// `<app_data>/agent`
    pub root: PathBuf,
}

impl AgentPaths {
    /// 打包后 sidecar 与主程序同目录（tauri externalBin 去掉 target triple 后缀）；
    /// 环境变量 `REDLARK_AGENT_BIN` 可覆盖（开发 / 测试）。
    pub fn resolve(app_data_dir: &Path) -> AppResult<Self> {
        let program = match std::env::var_os("REDLARK_AGENT_BIN") {
            Some(path) => PathBuf::from(path),
            None => {
                let exe = std::env::current_exe().map_err(|e| {
                    AppError::InternalError(format!("无法定位应用可执行文件：{}", e))
                })?;
                let dir = exe
                    .parent()
                    .ok_or_else(|| AppError::InternalError("无法定位应用目录".to_string()))?;
                dir.join(format!("redlark-agent{}", std::env::consts::EXE_SUFFIX))
            }
        };
        #[cfg(debug_assertions)]
        ensure_sidecar_fresh(&program)?;
        Ok(Self {
            program,
            root: app_data_dir.join("agent"),
        })
    }
}

/// 开发模式：sidecar 比 agent/src 里的源码旧时直接报错并说明怎么办。
/// tauri:dev 只在启动时编译一次 sidecar，之后改了工具（如新增 submit_*）运行中的应用仍用旧程序，
/// 模型拿不到新工具，只会表现为“模型没有提交……”这类含糊的错误。
#[cfg(debug_assertions)]
fn ensure_sidecar_fresh(program: &std::path::Path) -> AppResult<()> {
    fn newest(dir: &std::path::Path) -> Option<std::time::SystemTime> {
        let mut latest = None;
        for entry in std::fs::read_dir(dir).ok()?.flatten() {
            let path = entry.path();
            let time = if path.is_dir() {
                newest(&path)
            } else if path.extension().is_some_and(|e| e == "ts") {
                entry.metadata().and_then(|m| m.modified()).ok()
            } else {
                None
            };
            latest = latest.max(time);
        }
        latest
    }
    let source_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../agent/src");
    let (Some(source), Ok(binary)) = (
        newest(&source_dir),
        std::fs::metadata(program).and_then(|m| m.modified()),
    ) else {
        return Ok(()); // 找不到源码或程序时不拦（如 REDLARK_AGENT_BIN 指向别处）
    };
    if source > binary {
        // 已经 npm run agent:build 过（binaries/ 里的更新）：换上新程序，不用重启 tauri:dev
        let os = match std::env::consts::OS {
            "macos" => "apple-darwin",
            "windows" => "pc-windows-msvc",
            _ => "unknown-linux-gnu",
        };
        let built = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "binaries/redlark-agent-{}-{}{}",
            std::env::consts::ARCH,
            os,
            std::env::consts::EXE_SUFFIX
        ));
        let fresh = std::fs::metadata(&built)
            .and_then(|m| m.modified())
            .is_ok_and(|t| t >= source);
        if fresh && std::fs::copy(&built, program).is_ok() {
            tracing::info!("已换上新编译的 AI 助手程序：{}", built.display());
            return Ok(());
        }
        return Err(AppError::InternalError(
            "AI 助手程序比源码旧（agent/src 有更新）：请运行 npm run agent:build 后重启 npm run tauri:dev".to_string(),
        ));
    }
    Ok(())
}

/// pi 中使用的 provider id：内置 provider 用其 id，自定义端点为 `redlark-p<id>`
pub fn provider_key(provider: &AIProvider) -> String {
    match &provider.pi_provider {
        Some(id) if !id.trim().is_empty() => id.trim().to_string(),
        _ => format!("redlark-p{}", provider.id),
    }
}

/// 存放该提供商 API Key 的环境变量名
pub fn key_env(provider: &AIProvider) -> String {
    format!("REDLARK_KEY_{}", provider.id)
}

/// 模型的思考档：模型设置了合法值就用它，否则用任务默认
pub fn thinking_level(model: &AIModelConfig, task_default: &str) -> String {
    model
        .thinking_level
        .as_deref()
        .map(str::trim)
        .filter(|level| THINKING_LEVELS.contains(level))
        .unwrap_or(task_default)
        .to_string()
}

/// 交给 sidecar 的 RedLark 配置（与 agent/src/config.ts 的 RedLarkAgentConfig 一致，camelCase）
pub fn agent_config_json(model: &AIModelConfig) -> Value {
    let provider = &model.provider;
    json!({
        "provider": {
            "key": provider_key(provider),
            "piProvider": provider.pi_provider.as_deref().map(str::trim).filter(|s| !s.is_empty()),
            "name": provider.display_name,
            "baseUrl": provider.base_url,
            // 内置提供商换地址（如智谱按量付费平台），只认预设里写明的
            "baseUrlOverride": crate::services::provider_presets::base_url_override(provider),
            "api": provider.api,
            "apiKeyEnv": key_env(provider),
            "model": {
                "modelId": model.model_id,
                "name": model.display_name,
                "maxTokens": model.max_tokens.filter(|t| *t > 0),
                "temperature": model.temperature,
                "extraParams": model.extra_params.clone().filter(Value::is_object),
                "contextWindow": model.context_window.filter(|c| *c > 0),
                "reasoning": model.reasoning,
                "supportsImages": model.supports_images,
            }
        }
    })
}

/// sidecar 命令行参数（不含任何密钥）
pub fn launch_args(
    task: &AgentTask,
    model: &AIModelConfig,
    system_prompt_file: &Path,
    session: &SessionMode,
    skills: &[PathBuf],
) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    match session {
        SessionMode::Ephemeral => args.push("--no-session".into()),
        SessionMode::Persistent { dir, id, resume } => {
            args.push("--session-dir".into());
            args.push(dir.to_string_lossy().into_owned());
            args.push(if *resume { "--session" } else { "--session-id" }.into());
            args.push(id.clone());
        }
    }
    // 不加载任何外部资源：扩展 / MCP / 技能 / 提示模板 / AGENTS.md / 主题 / 项目 .pi。
    // 任务的工具里有 `mcp__` 开头的（AI 老师用拼读的 MCP 服务，由 sidecar 扩展注册）时才开 MCP：
    // `-ne` 也会关掉 pi 内置的 MCP 扩展，按 pi 文档用 `-e builtin:mcp` 单独加回；
    // agentDir 每次运行独立、工作目录里没有 .pi，不会读到其它 MCP 配置
    let uses_mcp = task.tools.iter().any(|t| t.starts_with("mcp__"));
    for flag in [
        "-ne",
        if uses_mcp { "" } else { "--no-mcp" },
        "-ns",
        "-np",
        "-nc",
        "--no-themes",
        "--no-approve",
    ] {
        if flag.is_empty() {
            continue;
        }
        args.push(flag.into());
    }
    if uses_mcp {
        args.push("-e".into());
        args.push("builtin:mcp".into());
        // 按需加载 MCP 工具（deferred）要用 pi 内置的 tool_search
        args.push("-e".into());
        args.push("builtin:tool-search".into());
    }
    // 显式指定的 skills 仍会加载（-ns 只关掉自动发现）
    for skill in skills {
        args.push("--skill".into());
        args.push(skill.to_string_lossy().into_owned());
    }
    // 带 skills 时开放 pi 的 read：pi 只在 read / bash 可用时把 skills 写进系统提示词；
    // sidecar 用 tool_call 处理器把 read 限定在 skill 目录（REDLARK_SKILL_DIRS，见 prepare_launch）
    let mut tools: Vec<&str> = task.tools.to_vec();
    if !skills.is_empty() && !tools.contains(&"read") {
        tools.push("read");
    }
    if tools.is_empty() {
        // 纯对话任务：不开放任何工具（含扩展工具）
        args.push("-nt".into());
    } else {
        args.push("--tools".into());
        args.push(tools.join(","));
    }
    args.push("--system-prompt".into());
    args.push(system_prompt_file.to_string_lossy().into_owned());
    args.push("--provider".into());
    args.push(provider_key(&model.provider));
    args.push("--model".into());
    args.push(model.model_id.clone());
    args.push("--thinking".into());
    args.push(thinking_level(model, task.default_thinking));
    args
}

/// 准备一次运行：校验密钥、创建运行目录（agentDir / 配置 / 系统提示词）、组装环境变量
pub fn prepare_launch(
    paths: &AgentPaths,
    task: &AgentTask,
    model: &AIModelConfig,
    session: SessionMode,
    workspace: Option<&TaskWorkspace>,
) -> AppResult<AgentLaunch> {
    let provider = &model.provider;
    if !provider.has_api_key() {
        return Err(AppError::ValidationError(format!(
            "请先在设置页为「{}」配置 API Key",
            provider.display_name
        )));
    }

    let io = |e: std::io::Error| AppError::InternalError(format!("准备运行环境失败：{}", e));
    // 每个进程独立的 agentDir：models.json 由 sidecar 按本次配置生成，并发运行互不覆盖
    let run_dir = paths
        .root
        .join("runs")
        .join(format!("{}-{}", task.name, uuid::Uuid::new_v4()));
    let agent_dir = run_dir.join("agent");
    // 默认空目录：不会加载任何项目资源；素材类任务在自己的工作目录里运行
    let cwd = workspace.map_or_else(|| paths.root.join("cwd"), |w| w.dir.clone());
    std::fs::create_dir_all(&agent_dir).map_err(io)?;
    std::fs::create_dir_all(&cwd).map_err(io)?;

    // pi 的设置（agentDir/settings.json）：模型服务出错（429 限流、过载）时自动重试的次数，
    // 「设置 → AI 任务」可改，默认 5 次（pi 默认 3 次；指数退避 2s → 32s）
    std::fs::write(
        agent_dir.join("settings.json"),
        json!({ "retry": { "maxRetries": crate::services::agent_settings::max_retries() } })
            .to_string(),
    )
    .map_err(io)?;
    let config_file = run_dir.join("config.json");
    std::fs::write(&config_file, agent_config_json(model).to_string()).map_err(io)?;
    let prompt_file = run_dir.join("system.md");
    std::fs::write(&prompt_file, &task.system_prompt).map_err(io)?;

    let args = launch_args(
        task,
        model,
        &prompt_file,
        &session,
        workspace.map_or(&[][..], |w| &w.skills),
    );
    let mut env = vec![
        (
            "PI_CODING_AGENT_DIR".to_string(),
            agent_dir.to_string_lossy().into_owned(),
        ),
        ("PI_OFFLINE".to_string(), "1".to_string()),
        ("PI_TELEMETRY".to_string(), "0".to_string()),
        (
            "REDLARK_AGENT_CONFIG".to_string(),
            config_file.to_string_lossy().into_owned(),
        ),
        (key_env(provider), provider.api_key.clone()),
    ];
    if let Some(w) = workspace {
        env.extend(w.env.iter().cloned());
        if !w.skills.is_empty() {
            let dirs = std::env::join_paths(&w.skills)
                .map_err(|e| AppError::InternalError(format!("准备运行环境失败：{}", e)))?;
            env.push((
                "REDLARK_SKILL_DIRS".to_string(),
                dirs.to_string_lossy().into_owned(),
            ));
        }
    }

    Ok(AgentLaunch {
        program: paths.program.clone(),
        args,
        env,
        cwd,
        run_dir: Some(run_dir),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "sk-moonshot-secret-0123456789";

    fn model(pi_provider: Option<&str>) -> AIModelConfig {
        serde_json::from_value(json!({
            "id": 11, "name": "kimi-k3", "displayName": "Kimi K3", "modelId": "kimi-k3",
            "description": null, "maxTokens": 32000, "temperature": 1.0,
            "thinkingLevel": null, "extraParams": {"top_p": 0.95}, "contextWindow": null, "reasoning": null,
            "isActive": true, "isDefault": true, "createdAt": "", "updatedAt": "",
            "provider": {
                "id": 2, "name": "moonshot", "displayName": "月之暗面", "baseUrl": "https://api.moonshot.cn/v1",
                "apiKey": SECRET, "description": null, "piProvider": pi_provider, "api": "openai-completions",
                "isActive": true, "createdAt": "", "updatedAt": ""
            }
        }))
        .unwrap()
    }

    fn task() -> AgentTask {
        AgentTask {
            name: "extract-words",
            system_prompt: "提示词".to_string(),
            tools: &["tokenize_text", "submit_words"],
            default_thinking: "low",
        }
    }

    #[test]
    fn builtin_provider_maps_to_pi_id_and_config_has_no_secret() {
        let m = model(Some("moonshotai-cn"));
        assert_eq!(provider_key(&m.provider), "moonshotai-cn");
        let config = agent_config_json(&m);
        assert_eq!(config["provider"]["apiKeyEnv"], "REDLARK_KEY_2");
        assert_eq!(config["provider"]["model"]["extraParams"]["top_p"], 0.95);
        assert!(!config.to_string().contains(SECRET));
        assert_eq!(config["provider"]["baseUrlOverride"], Value::Null);
    }

    #[test]
    fn zhipu_pay_as_you_go_overrides_the_builtin_address() {
        let mut m = model(Some("zai-coding-cn"));
        m.provider.base_url = "https://open.bigmodel.cn/api/paas/v4".to_string();
        let config = agent_config_json(&m);
        assert_eq!(config["provider"]["key"], "zai-coding-cn");
        assert_eq!(
            config["provider"]["baseUrlOverride"],
            "https://open.bigmodel.cn/api/paas/v4"
        );
    }

    #[test]
    fn custom_provider_gets_redlark_key() {
        let m = model(None);
        assert_eq!(provider_key(&m.provider), "redlark-p2");
        assert_eq!(agent_config_json(&m)["provider"]["piProvider"], Value::Null);
    }

    #[test]
    fn args_whitelist_tools_disable_resources_and_never_contain_the_key() {
        let m = model(Some("moonshotai-cn"));
        let args = launch_args(
            &task(),
            &m,
            Path::new("/tmp/system.md"),
            &SessionMode::Ephemeral,
            &[PathBuf::from("/skills/bilingual-handout")],
        );
        let joined = args.join(" ");
        assert!(
            joined.starts_with("--no-session -ne --no-mcp -ns -np -nc --no-themes --no-approve")
        );
        // 带 skills 时加上 pi 的 read（只能读 skill 目录，sidecar 限定），否则 pi 不把 skills 写进提示词
        assert!(joined.contains("--tools tokenize_text,submit_words,read"));
        // 显式 skill 跟在 -ns 之后（-ns 只关自动发现）
        assert!(joined.contains("--skill /skills/bilingual-handout"));
        assert!(joined.contains("--provider moonshotai-cn --model kimi-k3 --thinking low"));
        assert!(!joined.contains(SECRET));
    }

    #[test]
    fn mcp_tools_enable_only_builtin_mcp_and_sessions_persist() {
        let mut chat = task();
        chat.tools = &["ask_user", "mcp__pindu__*"];
        let persistent = |resume| SessionMode::Persistent {
            dir: PathBuf::from("/data/tutor/sessions"),
            id: "abc-1".to_string(),
            resume,
        };
        let args = launch_args(
            &chat,
            &model(Some("moonshotai-cn")),
            Path::new("/tmp/s.md"),
            &persistent(false),
            &[],
        );
        let joined = args.join(" ");
        assert!(joined.starts_with("--session-dir /data/tutor/sessions --session-id abc-1 -ne -ns"));
        assert!(!joined.contains("--no-mcp"));
        assert!(joined.contains("-e builtin:mcp -e builtin:tool-search"));
        assert!(joined.contains("--tools ask_user,mcp__pindu__*"));
        let resumed = launch_args(
            &chat,
            &model(Some("moonshotai-cn")),
            Path::new("/tmp/s.md"),
            &persistent(true),
            &[],
        );
        assert!(resumed.join(" ").contains("--session abc-1"));
        // 其它任务仍然关掉 MCP
        let plain = launch_args(
            &task(),
            &model(Some("moonshotai-cn")),
            Path::new("/tmp/s.md"),
            &SessionMode::Ephemeral,
            &[],
        );
        assert!(plain.contains(&"--no-mcp".to_string()));
        assert!(!plain.join(" ").contains("builtin:mcp"));
    }

    #[test]
    fn task_without_tools_disables_all_tools() {
        let mut no_tools = task();
        no_tools.tools = &[];
        let args = launch_args(
            &no_tools,
            &model(Some("moonshotai-cn")),
            Path::new("/tmp/s.md"),
            &SessionMode::Ephemeral,
            &[],
        );
        assert!(args.contains(&"-nt".to_string()));
        assert!(!args.contains(&"--tools".to_string()));
    }

    #[test]
    fn thinking_level_prefers_valid_model_setting() {
        let mut m = model(Some("moonshotai-cn"));
        assert_eq!(thinking_level(&m, "low"), "low");
        m.thinking_level = Some("high".to_string());
        assert_eq!(thinking_level(&m, "low"), "high");
        m.thinking_level = Some("turbo".to_string());
        assert_eq!(thinking_level(&m, "medium"), "medium");
    }

    #[test]
    fn prepare_launch_writes_files_without_secret_and_passes_key_by_env() {
        let root =
            std::env::temp_dir().join(format!("redlark-agent-test-{}", uuid::Uuid::new_v4()));
        let paths = AgentPaths {
            program: PathBuf::from("/bin/redlark-agent"),
            root: root.clone(),
        };
        let launch = prepare_launch(
            &paths,
            &task(),
            &model(Some("moonshotai-cn")),
            SessionMode::Ephemeral,
            None,
        )
        .unwrap();
        let run_dir = launch.run_dir.clone().unwrap();
        let config = std::fs::read_to_string(run_dir.join("config.json")).unwrap();
        assert!(!config.contains(SECRET));
        assert_eq!(
            std::fs::read_to_string(run_dir.join("system.md")).unwrap(),
            "提示词"
        );
        assert!(launch
            .env
            .iter()
            .any(|(k, v)| k == "REDLARK_KEY_2" && v == SECRET));
        assert!(launch
            .env
            .iter()
            .any(|(k, v)| k == "PI_OFFLINE" && v == "1"));
        assert!(launch.cwd.ends_with("cwd"));
        // pi 的重试设置写进了本次的 agentDir
        let settings =
            std::fs::read_to_string(run_dir.join("agent").join("settings.json")).unwrap();
        assert!(settings.contains("\"maxRetries\":"));
        let _ = std::fs::remove_dir_all(root);

        let mut no_key = model(Some("moonshotai-cn"));
        no_key.provider.api_key = "PLEASE_SET_YOUR_API_KEY".to_string();
        assert!(matches!(
            prepare_launch(&paths, &task(), &no_key, SessionMode::Ephemeral, None),
            Err(AppError::ValidationError(_))
        ));
    }
}
