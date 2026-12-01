# CLAUDE.md — 拼读 Pindu.app（RedLark 仓库）

> **语言（硬性）**：与用户的所有对话、回复、进度汇报、提问、总结一律用中文（中文为母语来写，不中英夹杂成句）；代码、命令、路径、标识符保持原样。子代理的报告与跨会话消息也用中文。
>
> 面向 AI 编码助手与新成员的工程说明。描述的是**当前代码的真实状态**（含已知债务），而非理想设计。
> 修改架构或规范时请同步更新本文件（流程：`harness-governance` Skill）。上次重建：2026-10-03；局部更新：2026-10-06（B4/B5 分层收口）；2026-10-18（D73–D80 计划与一天的练习、审查修复）；2026-10-07（前端 UI 体系选定 shadcn/ui）；2026-10-10（词汇本与词组、词形库 D47、新建短文规划改后台任务、朗读偏好）；2026-10-13（只支持 macOS 与 Windows、随应用分发 ONNX Runtime）；2026-11-27（试卷库 / 模拟考试，D90）；2026-11-28（照原卷录入，D91）；2026-11-29（对话练习：所有素材、素材全文做背景、按天记时长，D95 / 089）；2026-11-30（对话练习：开放式对话、老师说话时的回声误判与音量，D96；会教的聊天伙伴、记住学生、收音，D99）。

## 1. 项目速览

拼读（Pindu.app）是 RedLark 的产品之一：Tauri 2 + React 19 的跨平台桌面英语学习应用，bundle id `com.redlark.pindu-app`。
**支持的系统**：只支持 macOS 与 Windows（2026-10-13 起放弃 Linux，中期内不考虑）。安装包、更新包与 `latest.json` 只有 darwin-aarch64 / darwin-x86_64（universal 包）与 windows-x86_64；CI 的 `verify` 仍跑在 Ubuntu 上（只做编译检查与测试），所以 `scripts/ffmpeg/`、`scripts/whisper/`、`agent/scripts/build.mjs` 保留 Linux 本机目标，只给 CI 用、不分发。macOS 最低 10.15；发音评估与语音输入依赖的 ONNX Runtime 需要 macOS 13.4 以上、Apple 芯片 14 以上，版本不够时只是这两项不可用。
**命名**：面向用户的产品名中文「拼读」、英文「Pindu.app」（窗口标题、侧边栏、安装包、README）；RedLark 是出品方（发布者、版权、仓库）。已用于标识、路径与包名的 `redlark`（`redlark-agent`、`redlark_app_lib`、`REDLARK_*` 环境变量、`com.redlark.pindu-app`）保留不改；「自然拼读」只指教学方法，不作产品名。
核心价值：**把自己身边的英语素材，变成每天能学、能练、能复习的学习资源。** 产品定位与宣传主张以 `docs/product/value-proposition.md` 为共同依据；现有能力与使用条件以 README 和实现为准。AI 是部分素材整理、补充与讲解的实现手段；日程与复习排期由规则执行。资料本地保存，AI / 语音请求会向用户配置的服务商发送相关内容。

| 层 | 技术 |
|---|---|
| 前端 | React 19 · TypeScript ~6.0 · Vite 8 · **UI：shadcn/ui（Radix）+ Tailwind CSS v4 + lucide-react**（唯一 UI 体系，无 CSS Modules） |
| 桌面壳 | Tauri 2（plugins: opener, process；`withGlobalTauri: true`，开发模式自动打开 DevTools） |
| 后端 | Rust 2021 · tokio · sqlx 0.8 (sqlite, migrate, WAL) · reqwest · thiserror |
| AI | 内置 agent harness：pi（`@earendil-works/pi-coding-agent`，RPC sidecar `redlark-agent`，bun 单文件） |
| 数据库 | SQLite，文件 `<数据目录>/vocabulary.db`（数据目录见 §4.3），启动时先备份再跑 `src-tauri/migrations/` |
| 外部服务 | OpenAI 兼容接口（AI 分析/规划；种子提供商 OpenRouter / MiniMax / 月之暗面 / DeepSeek，均可「同步模型」读取 `/models`）· 火山引擎豆包语音合成（TTS，V3 HTTP 单向流式，带 SHA256 音频缓存）· ffmpeg / ffprobe（视频库：转码、精确切分、波形与缩略图；最小 LGPL 版随应用分发（externalBin，`scripts/ffmpeg/` 从固定版本源码编译），查找顺序见 `media.rs`）· whisper.cpp（视频没有字幕时在本机识别英文语音，`whisper-cli` externalBin，`scripts/whisper/` 用 cmake 从固定版本源码编译；模型（默认 small.en，设置里可选 base.en / medium.en）第一次识别时下载到 `<数据目录>/models/`，D61）· ONNX Runtime（发音评估与语音输入的推理库：`scripts/onnxruntime/` 准备微软在 NuGet 上发布的官方包 Microsoft.ML.OnnxRuntime（GitHub 上的仓库 2026-11 起消失，D94），Apple 芯片与 Windows 用 1.28.0，Intel Mac 用 1.23.2，Mac 合成一个通用库；不链接进程序，运行时加载，`src-tauri/src/onnx_runtime.rs`；macOS 打进 Contents/Frameworks（`tauri.macos.conf.json`；正式包开着 hardened runtime，`Entitlements.plist` 要带 disable-library-validation 才加载得了，另带录音权限，`check-release-invariants.py` 强制），Windows 放资源目录（`tauri.windows.conf.json`）） |
| 包管理 | npm（有 package-lock.json）+ Cargo；工具链版本本地与 CI 一致：Rust 见 `rust-toolchain.toml`，Node 见 `.nvmrc`，升级只改这两处 |

**无路由库、无状态管理库**；UI 组件库唯一选择是 shadcn/ui（源码在 `src/components/ui/`，不引入其它 UI 库）。页面切换靠 `App.tsx` 里的 `currentPage` 字符串 + `pageParams`。

## 2. 常用命令

```bash
npm install                 # 前端依赖
npm run tauri:dev           # 开发（前端 :1420 + Rust 热编译）
npm run agent:install       # agent sidecar 依赖（首次）；npm run agent:build 编译当前平台 sidecar（tauri:dev / package 会自动编译）
npm run ffmpeg:prepare      # 随应用分发的 ffmpeg / ffprobe（缺失或 build.sh / sources.json 变了时下载固定版本源码并编译，需 meson / ninja / pkg-config，x86 需 nasm；tauri:dev / verify / package 会自动调用）
npm run whisper:prepare     # 随应用分发的 whisper-cli（识别字幕；缺失或配置变了时编译，需 cmake + C/C++ 编译器；tauri:dev / verify / package 会自动调用）
npm run onnxruntime:prepare # 随应用分发的 ONNX Runtime（发音评估、语音输入；下载固定版本的官方库到 src-tauri/resources/onnxruntime/；tauri:dev / verify / package 会自动调用）
npm run agent:test          # agent sidecar 工具测试（node --test）
npm run verify              # 一键验证（= bash scripts/verify.sh）：SQL/IPC/类型/CSS 变量静态检查 + tsc + lint 棘轮 + 前端测试 + cargo fmt/check/clippy/test
npm run type-check          # tsc --noEmit
npm run lint                # eslint src（flat config：eslint.config.js）
npm run lint:ratchet        # error=0（含 no-explicit-any / no-console），warning 只减不增（基线 .eslint-baseline.json 当前为空）
npm test                    # node --test（零依赖），测试文件 src/**/*.test.ts
python3 scripts/check-sql.py            # Rust 中的静态 SQL 在迁移终态 schema 上 EXPLAIN
python3 scripts/check-ipc-contract.py   # 前端 invoke ↔ lib.rs 注册 ↔ 命令签名
python3 scripts/check-type-sync.py      # 同名类型：Rust serde 实际键 ↔ TS 接口字段（前端读到 undefined 的根源）
python3 scripts/check-css-vars.py        # CSS var(--x) 引用必须有定义（未定义会让整条声明静默失效）
python3 scripts/check-time.py            # 时间约定棘轮：time.rs 之外的取时 / 旧格式写入只减不增（--list 列出位置）
python3 scripts/check-release-invariants.py [--update]  # 升级安全：identifier / 库文件名不变，已发布迁移不改（新迁移用 --update 登记进 migrations.lock）
python3 scripts/schema-snapshot.py --table <t>   # 迁移终态表结构（不要凭迁移片段猜列）
cd src-tauri && cargo test  # 后端测试（crate 内 #[cfg(test)]，内存 SQLite）
npm run package             # 一键构建本机安装包（= ./build.sh / build.cmd → scripts/package.mjs）：环境检查 → 依赖 → sidecar → tauri build → release/<版本>-<triple>/
npm run package:check       # 只检查构建环境；选项 --target mac-universal|mac-arm|mac-intel|win|win-arm、--bundles、--no-bundle、--debug、--clean
                            # 开发者本地打包工具（只能打本机系统的包，macOS ad-hoc 签名）。正式发布走 GitHub Releases：未签名安装包 + 应用内更新，CI 带 TAURI_SIGNING_PRIVATE_KEY 时额外生成签名的更新包（docs/RELEASING.md）
npm run clean               # 清 dist、target、vite 缓存
npm run clean:release       # 发版后清本机（只列出；--apply 才删）：打包产物、正式包编译缓存、散落的编译目录、回归测试留下的测试包与运行数据；--debug 另清开发编译缓存；有程序在用的自动跳过
```

后端测试写在 crate 内（`#[cfg(test)] mod tests`），内存库与种子数据用 `src-tauri/src/test_support.rs`；规范见 `.claude/skills/deliver-backend-rust/references/rust-test-standard.md`。
日志（规范 `docs/LOGGING.md`；网络错误一律经 `net_error::describe` 写出原因分类与完整错误链；启动时记运行环境）：`<app_data_dir>/logs/app.log`（每行一条 JSON `{timestamp, level, component, message, details?, fields?}`；超过 5MB 轮转为 app.1 … app.4.log，总量约 25MB 封顶；写入队列有上限，满了丢弃并补记条数）。统一入口：`Logger`（Tauri 状态）、`tracing` 宏（拿不到 Logger 的代码直接用）、第三方库的 `log` / `tracing`（只收 WARN 以上）、前端 `write_client_log`、panic 钩子，全部经 `log_bridge.rs` / `logger.rs` 写入同一个文件；命令进出自动带请求编号与耗时。分级记录：低于最低级别的不写，「设置 → 通用 → 诊断」可调（`get_log_level` / `set_log_level`，存 `app_settings` 的 `log.level`，`services/log_settings.rs`；未设置时发布版 INFO、开发版 DEBUG）。AI 助手每次运行由 `agent/run_log.rs` 记 `[任务名#编号]` 开头的执行日志（开始 / 自动重试与原因 / 工具校验退回 / 结束用量 / 模型原始错误 / 失败附 stderr；DEBUG 再记消息与工具结果，均去掉密钥）。`get_system_logs(limit)` 只读文件末尾、`open_log_folder` 在访达中打开（`handlers/system.rs`）；前端有 LogViewer / DevTools 浮层。

## 3. 目录地图

```
src/                          前端
├── App.tsx                   页面 switch 路由（见 §5.1），ErrorBoundary + ToastProvider + DevTools
├── api/client.ts             TauriApiClient：封装 invoke，永远返回 ApiResult<T>，不抛异常
├── api/errors.ts             IPC 错误解析 `{code,message}`（纯函数，有 node 测试）
├── navigation.ts             类型化路由表 `RouteParams` / `PageKey` / `NavigateFn`（见 §5.1）
├── services/                 继承 BaseService，一个功能域一个文件（见 §5.2）
├── types/                    与 Rust types 对应的 TS 类型；index.ts 统一导出
├── hooks/                    useAsyncData / useAudioPlayer / useSentencePlayer（短文逐句朗读）/ usePlanPractice（计划卡「继续学习」）/ useTheme（全局单一主题状态，含跟随系统）/ useUpdater（应用更新的全局状态：自动检查偏好、下载进度、跳过的版本）/ useToday / useImeGuard
├── utils/                    datetime（时间唯一入口）、errorHandler、schedulePick、learningHeatmap 等纯函数（多数有 node 测试）
├── pages/                    各页面 `XxxPage.tsx`；子目录放页面私有组件：settings/（设置面板）· plan-detail/（计划详情页签）· calendar/ · passage-detail/ · passage-import/
├── components/ui/            shadcn/ui 原语（`npx shadcn@latest add` 生成，kebab-case 文件）
├── components/               业务组件，一目录一组件（Component.tsx + index.ts），组合 ui/ 原语
├── components/AppShell/      桌面外壳：shadcn Sidebar + 顶栏面包屑，包裹除 `FOCUS_PAGES`（单词拼读、短文练习）外的所有页面
├── lib/utils.ts              `cn()` 类名合并
└── styles/app.css            唯一全局样式：Tailwind 入口 + shadcn 主题 token（`@theme inline`，dark 跟随 data-theme）

src-tauri/
├── src/lib.rs                Tauri Builder：解析目录 → Logger → startup::open_database → app.manage(pool/logger/AppDirs/StartupStatus)；generate_handler! 注册全部命令
├── src/app_paths.rs          数据 / 缓存目录与库文件名的唯一 owner（发布版按 identifier，开发版 `-dev` 目录，`PINDU_DATA_DIR` 覆盖）
├── src/startup.rs            启动时打开并升级数据库：对账 → 备份 → 迁移；失败返回 StartupFailure（前端 StartupGate 显示错误页）
├── src/handlers/             ① 接口层：#[tauri::command]，按功能域拆分（见 §4.2）
├── src/services/             ② 业务层：XxxService::new(Arc<SqlitePool>, Arc<Logger>)
├── src/repositories/         ③ 数据访问层：所有 SQL 只应出现在这里
├── src/types/                serde 类型（common / wordbook / study / ai_model / tts / word_analysis / passage）
├── src/error.rs              AppError + AppResult<T>
├── src/logger.rs             文件日志，api_request / api_response / info / error
├── src/database/mod.rs       MIGRATOR（内置迁移）、connect（WAL, synchronous=Normal, create_if_missing）、vacuum_into（整库备份）
├── src/agent/                内置 agent harness（pi sidecar）：protocol · config · session · tasks · catalog（pi 内置目录）（见 docs/agent-harness/DESIGN.md）
├── src/exam/                 试卷（模拟考试）的规则唯一 owner：6 种作答原型（select / match / fill / order / write / speak）的结构校验 `validate`、客观题判分与评分标准折算 `grade`、参考分换算 `scale`、现有 9 种题型到原型的映射 `legacy`（纯函数；类型在 `types/exam.rs`，D87）
├── src/lemma.rs              词形与词组位置的唯一 owner（Rust 端）：WordNet 词形库 + morphy、词组按标注写法 / 连着出现匹配，与 shared/lemma 同一实现（D47）
├── src/prompts.rs            提示词渲染唯一 owner（见 §6）；src/time.rs 取时与格式唯一入口（见 §7.5）；src/menu.rs macOS 中文菜单
├── src/mcp/                  拼读的 MCP 服务（给 AI 老师 / pi 用的工具，D55）：只在本机、带令牌，第一次打开 AI 老师对话时启动
├── src/lan/                  局域网设备互传唯一 owner（`LanNode`）：UDP 组播发现 `224.0.0.167:53318` + HTTPS 双向证书（自签，身份 = 证书 SHA-256，`<数据目录>/lan/identity.pem`）+ 6 位数字配对（先承诺后揭示，两边都要确认数字一致）；组播只当线索，设备信息一律经钉住证书的 `/register` 确认（已配对设备按最后的地址定期探测）；默认关闭，「设置 → 附近的设备」开启；已配对设备在 `lan_devices`（方案 `.claude/work/lan-pairing/plan.md`）；传送素材在 `lan/transfer.rs`（offer 等接收方确认 → manifest → 逐个文件流式上传、可续传、sha256 校验 → finish 导入，协议 `transfer-protocol.md`），素材包格式 `lan/package.rs`（业务对象、包内引用，不含本机编号），导出 / 导入 `services/lan_export.rs` / `lan_import.rs`（一个事务，每次新建；计划可连同进度原样恢复）
├── src/process.rs            子进程创建唯一入口 `process::command`（Windows 上不弹命令行窗口；AI sidecar 与 ffmpeg 都经它，不直接 `Command::new`）
├── src/onnx_runtime.rs       ONNX Runtime 加载唯一入口（发音评估、语音输入共用）：运行时加载随应用分发的库，加载不了（缺文件、macOS 版本太低）时这两项不可用、其余功能不受影响
├── src/local_tts/            本机朗读声音（免费，不要账号）：Kokoro-82M int8 ONNX + misaki 读音词典（均 Apache-2.0），第一次用前下载到 `<数据目录>/models/kokoro/`（约 115 MB，HF 国内镜像 → 官方，词典走 jsDelivr）；`g2p.rs` 英文 → 音素（词典 → 去后缀查词干 → CMUdict → 逐个字母），`model.rs` 推理（会话常驻、空闲卸载），输出 24 kHz WAV；`services/tts.rs` 按偏好 `engine`（auto 连了豆包用豆包、没连用本机 / local / volcengine）分发
├── src/dictation.rs          语音输入：SenseVoice-Small（int8 ONNX，`ort`，按需下载到 `<数据目录>/models/sense-voice-small/`；FunASR 模型协议，注明出处、保留模型名），前处理与解码照 sherpa-onnx（fbank 逐值对照 kaldi-native-fbank）
├── src/model_download.rs     本机模型文件下载（发音评估、语音输入共用）：多个地址依次试、sha256 校验、30 秒没数据算断、可停止；字幕识别的大模型另有续传与来源选择
├── src/pronunciation/        本机发音评估（看 · 说）：fbank（kaldi 80 维，ZIPA / SenseVoice 两套参数）· model（ZIPA small int8 ONNX，`ort`，按需下载到 `<数据目录>/models/`）· dict（CMUdict → IPA）· score（CTC 对齐 + GOP + 内置打分树，speechocean762 训练）；方案与实测在 `.claude/work/pronunciation-spike/`
├── src/media.rs              ffmpeg / ffprobe 调用唯一 owner：定位、读取信息、转码与精确切分（进度 + 取消）、波形峰值、缩略图
├── src/jobs.rs               后台任务唯一 owner：提交即返回 jobId，agent / media 两条队列，进度与结果经 `job-updated` 事件推送；只放内存（见 §4.4）
├── src/prompts/agent/*.md    agent 任务提示词，include_str! 编译进二进制（见 §6）
├── migrations/001..089_*.sql
└── src/test_support.rs       #[cfg(test)] 内存库与种子数据

scripts/ffmpeg/                随应用分发的 ffmpeg：sources.json（版本 + sha256）、build.sh（LGPL 最小配置，含文字字幕解码 / srt、wav 输出）、prepare.mjs（→ src-tauri/binaries/ffmpeg-<triple>，`.ffmpeg-<triple>.recipe` 记编译配置指纹）；许可证随包分发在 src-tauri/licenses/
scripts/whisper/               随应用分发的 whisper-cli：sources.json（whisper.cpp 版本 + sha256）、prepare.mjs（cmake；macOS Metal，其余 CPU → src-tauri/binaries/whisper-cli-<triple>）
scripts/onnxruntime/           随应用分发的 ONNX Runtime：sources.json（NuGet 官方包版本 + sha256 + 包内库路径；Apple 芯片与 Windows 1.28.0，Intel Mac 1.23.2）、prepare.mjs（下载、校验，Mac 两个架构合成通用库 → src-tauri/resources/onnxruntime/，不入库）；运行时由 src-tauri/src/onnx_runtime.rs 加载
shared/lemma/                 词形库（前端与 sidecar 共用）：wordnet.json（scripts/lemma/build.mjs 从官方 WordNet 3.0 生成，入库；许可证随包分发在 src-tauri/licenses/）、morphy.ts（词形还原）、phrase.ts（词组位置）、cases.json（与 Rust 端共用的用例）
agent/                        agent sidecar 的 TS 工程（pi RPC + RedLark 工具）；npm run agent:build → src-tauri/binaries/redlark-agent-<triple>（不入库）
docs/agent-harness/           agent harness 设计（DESIGN.md）与决策记录（DECISIONS.md，追加式）
docs/RELEASING.md             发版流程：改版本号 → docs/releases/vX.md 更新说明 → 打标签 → CI 出 Release 草稿（安装包 + 更新包 + latest.json）→ 发布（自动同步到 OSS 镜像）；更新签名私钥管理
.claude/skills/                SDD harness：开发 workflow 与领域能力 Skill（见 §10）
.claude/work/<work-id>/        跨会话 work item（brief / plan / progress / evidence / analysis；只在本机，不入库）
.claude/hooks/                 PreToolUse 守卫：拦截修改历史迁移、删库、输出密钥
scripts/validate-skills.sh     Skill 目录结构校验
docs/NAMING_CONVENTIONS.md     前后端命名规范（本文件 §7.2 是摘要）
docs/LOGGING.md                日志规范：级别含义、记在哪里、不能记什么、改动自查（本文件 §7.3 是摘要）
```

## 4. 后端架构（Rust）

### 4.1 三层调用链

```
#[tauri::command] handler
  ├─ app.state::<SqlitePool>() / app.state::<Logger>()
  ├─ logger.api_request(cmd, params)
  ├─ let service = XxxService::new(Arc::new(pool.inner().clone()), Arc::new(logger.inner().clone()));
  ├─ match service.do_thing().await { Ok → logger.api_response(cmd, true, ..); Err → api_response(cmd, false, ..) }
  └─ 返回 AppResult<T>
Service  ── 业务校验（ValidationError）、跨 Repository 协调、事务
Repository ── sqlx 查询、Row → 类型映射、批量查询（已修过多处 N+1）
```

规则：
- **Handler 不写 SQL、不写业务逻辑**；新命令 = handler 薄封装 + service 方法 + repository 方法。
- Service / Repository 实例是轻量的（只持有 `Arc<SqlitePool>` + `Arc<Logger>`），每次请求 new 一个即可。
- 需要多表一致性的操作在 Service 层开 `pool.begin()` 事务（参考 `services/study_plan.rs`、`services/practice.rs`）。
- 所有命令返回 `AppResult<T>`，不要返回 `Result<T, String>`。`AppError` 手写 `Serialize`，前端收到 `{code, message}`（解析在 `src/api/errors.ts`）。

### 4.2 Handler 模块与命令归属

| 文件 | 命令（节选） |
|---|---|
| `handlers/wordbook.rs` | get_word_books, get_word_book_detail, get_word_book_statistics, get_global_word_book_statistics, create/update/delete_word_book（`tag_ids`）, restore_word_book |
| `handlers/material.rs` | get_tags（含各类素材数量）, create_tag（1–10 字，同名复用）, rename_tag（同名即合并）, delete_tag, set_material_tags（kind + refId 整体替换）, get_material_settings / save_material_settings（「设置 → 素材与计划」：单词本 / 短文 / 视频 / 学习计划处理参数的默认值，app_settings 键 `material.defaults` 整体 JSON，`services/material_settings.rs` 归一化；前端 `useMaterialSettings` 缓存）, get_word_materials（一个词出现在哪些短文 / 切片）, get_book_word_materials（单词本各词的出现次数）, get_material_linked_plans（kind + refId：用到这个素材的学习计划，词汇本 / 短文与场景片段共用（原始视频不关联计划）；列表上的计划数 `linked_plans` 同一口径，前端 `components/LinkedPlans`）；词索引在 `repositories/passage_word_repository.rs`，词形在 `services/word_forms.rs` |
| `handlers/word.rs` | get_words_by_book（分页/搜索/词性过滤）, add_word_to_book / update_word（单词与释义必填、本内不重名）, delete_words（批量，单事务；单个删除也走它）, find_existing_words, generate_word_examples（AI 补充 append / 重新生成 replace 例句） |
| `handlers/study_plan.rs` | get_study_plans, get_study_plan, generate_study_plan_schedule（默认顺序，立即完成）, start_study_plan_ordering（planId：计划按词汇本顺序建好后，后台任务 plan_ordering 按从易到难重排还没练过的日程，计划卡 / 详情显示进度，排不好保持原顺序，`PlanPaceService::reorder_open`）, create_study_plan_with_schedule, start/complete/terminate/restart/publish/delete_study_plan, pause/resume_study_plan（暂停 / 继续，继续时顺延）, get_study_plan_words, batch_remove_words_from_plan, get_study_plan_schedules, get_study_plan_calendar_data, get_plan_memory_overview, get_study_statistics, get_study_plan_statistics, get_study_plan_word_books, update_study_plan_basic_info（任何状态）, preview_study_plan（确定性预览，不用 AI）, set_plan_period（改计划天数，可同时换标准 ↔ 长期记忆：还没学的词与没做的练习按剩下的天数重新分，D77）, add_word_books_to_plan（追加单词本） |
| `handlers/practice.rs` | start_practice_session, submit_step_result（`kind`: learn 首次作答 / retry 纠正后重考 / review 当轮小测；成绩与日程完成只看 learn）, save_practice_progress（中途时长落库，恢复后继续累计）, pause/resume/complete/cancel_practice_session, get_incomplete_practice_sessions, get_practice_session_detail, get_plan_practice_sessions |
| `handlers/analysis.rs` | create_word_book_from_analysis |
| `handlers/statistics.rs` | get_learning_growth（首页学习成长，D87：认识的词（只增不减）与下一站、累计学习时长与天数、本周目标（一周 3 天、每天学满 10 分钟）、最近 12 周的学习时长 / 词汇量、进步之星，`services/growth.rs`；前端 `components/GrowthOverview`）, get_badges / mark_badges_seen（徽章，D88：七枚会升级的徽章各 5 级（第七枚「对话」D92：说了 5 句以上、用上练习词汇的对话练习，同一份素材一天一次，`growth_repository::counted_dialogues`），门槛在 `services/badges.rs::TRACKS`，只数不同的篇 / 题组 / 句，按已有记录现算，到了某一级记进 `badges_earned`（`<徽章>_<级>`）后一直算数；升了级没看过的是新的，App 级 `components/Badges` 的 `BadgeCelebration` 在首页 / 今天的学习总结 / 单词练习结果页与 `GROWTH_CHANGED_EVENT`（`utils/badges.ts::notifyGrowthChanged`，题组交卷停在结果上、计划详情标记读完时）时弹出庆祝；页面 `badges`）, get_growth_note / refresh_growth_note（首页「AI 老师的观察」，D89：程序整理事实、AI 老师写两三句鼓励与提点，数字须出自事实，存 app_settings `growth.note`，学习记录变了且隔几小时才重写，`services/growth_note.rs`；前端 `components/GrowthOverview/TeacherNote.tsx`，没配 AI 时显示规则算的进步之星）, get_daily_learning_activity（首页热力图：每个本地日期练过 / 学会的单词数）, get_database_statistics, reset_user_data（初始化：清空全部学习内容、视频文件与 AI 老师的对话，保留配置表、标签名与朗读缓存；有后台任务在跑时拒绝）, reset_selected_tables（表名只接受库里存在的用户数据表，配置表受保护）, delete_database_and_restart |
| `handlers/calendar.rs` | get_today_study_schedules, get_calendar_month_data（日状态/月统计在 `services/calendar.rs` 纯函数 `build_month`） |
| `handlers/diagnostics.rs` | diagnose_study_plan_data, diagnose_calendar_data, diagnose_today_schedules（仅开发排查，前端不调用；只在 debug 构建编译与注册，`#[cfg(debug_assertions)]`） |
| `handlers/ai_model.rs` | get_all_ai_providers / get_all_ai_models（列表一律返回 `AIProviderSafe`/`AIModelConfigSafe`：has_api_key + 前 4 位预览）, set_default_ai_model, create/update/delete_ai_provider（含 `piProvider` / `api`）|model（生成参数为 `generation: ModelGenerationSettings`，整体替换）, list_provider_remote_models（pi 目录 + 远端 /models）, get_agent_catalog_providers / get_agent_catalog_models（pi 内置目录）, test_ai_model |
| `handlers/word_analysis.rs` | extract_words_from_text, generate_words_from_intent（按描述生成单词，避开本内已有词；有场景描述时可以不填描述，按场景生成）, suggest_vocab_topics（按词汇本场景描述给 4–6 条词汇需求建议）, start_material_words（PDF / 图片 / Word 交给 AI 阅读后提词，后台任务 kind material_read，结果在 job.result、与 extract_words_from_text 同结构；词汇表与画线词组直接成为候选，素材只有文章时再按正文提取，D52）, start_word_analysis（后台任务：分批拼读 + 例句，完成后直接加入单词本；关掉弹窗也继续）, analyze_word（单个词「AI 补全」，只返回不保存） |
| `handlers/jobs.rs` | list_jobs, cancel_job, remove_job, clear_finished_jobs, quit_app（有任务在跑时关窗 / ⌘Q 先发 `quit-requested` 让前端确认）, set_quit_guard（key + active：页面登记「有没存的内容」，关窗 / ⌘Q / 程序坞退出时即使没有任务也先发 `flush-before-quit` 让前端存完再 quit_app，4 秒兜底照常退出；前端 `hooks/useQuitGuard`，考试作答页在用） |
| `handlers/word_explanation.rs` | generate_word_explanation（agent 实时生成，不落库；流式增量经 `word-explanation-delta` 事件推送，按 requestId 过滤；返回正文 + 推荐追问 `follow_ups`）, ask_word_tutor（`request: WordTutorRequest`：带上正在看的讲解与最近对话，AI 老师答疑；也可以围绕一句（`sentence`）或整篇短文 / 场景片段（`passageId`：标题、逐句原文与译文、词汇、片段已有的内容讲解，`messages/passage_tutor.md`；原文页签工具栏、视频内容讲解标题栏的学士帽图标）或计划某一天的全部练习（`planDay`：那天的单词检查点、每套题的逐题作答、朗读，`messages/day_tutor.md`；今天的学习总结的「AI 老师点评」，D80）或一次完成的练习（`attemptId`：短文原文、成绩、逐题的正确答案与学生的答案、讲解与开放题评语，`messages/attempt_tutor.md`；短文练习结果卡片的「AI 老师点评」，打开先点评、再接着问，D67），增量事件 `word-tutor-delta`，返回 `TutorReply` 正文 + 推荐追问；对话不落库） |
| `handlers/tutor.rs` | AI 老师独立对话（D55）：get_tutor_conversations（pi 会话列表 + 置顶 / 归档 + 来源 parentId；第一次读时 pi 每读好一批经 `tutor-conversations-partial` 推送，D60）, search_tutor_conversations（标题与对话内容，内容匹配带前后一段）, fork_tutor_conversation（从一条学习者消息「重新问」：sidecar `--redlark-fork` 用 pi 复制这条之前的对话，返回新对话 id）, open_tutor_conversation（pi `get_messages`）, send_tutor_message（`request: TutorSendRequest`，没有 conversationId 时开新对话（拼读生成 id，`--session-id`），返回对话 id；空闲 prompt、运行中 steer；图片随消息发，PDF / Word 放进对话的资料夹 `agent/tutor/files/<id>/`，消息末尾加「〔附件：…〕」）, stop_tutor_conversation（先 clear_queue 再 abort，返回被清掉的排队消息）, set_tutor_queue（改 pi 的排队消息：清空后按顺序重排）, answer_tutor_question（回答工具的提问，pi extension_ui_response）, rename_tutor_conversation（pi 会话名）, set_tutor_conversation_flags, delete_tutor_conversation（删 pi 会话文件）；回答以 pi 原始事件经 `tutor-event` 推送（带全局递增序号；会话记着正在写的回答等现状，open 时连同序号交给界面接着补，D58）, get_tutor_activity（各对话在回答 / 等回答；变化经 `redlark_activity` 事件推送，侧边栏「AI 老师」的数量标记（在回答 / 等你回答），`hooks/useTutorActivity` + `components/TutorActivity`）；常驻进程在 `agent/chat.rs`（`ChatHub`，Tauri 状态） |
| `handlers/dialogue.rs` | 对话练习（D92，`.claude/work/dialogue-practice/`）：get_dialogue_preparation（kind + refId：素材名、候选词与学习情况、默认挑的词、最近 5 次练习；通话界面已不用）, start_dialogue（`request: StartDialogueRequest`：kind passage / word_book / video（原始视频，要有字幕）/ exam / plan + refId，可指定 words、mode auto / roleplay / chat（通话界面都不传：玩法交给老师）；素材整理在 `services/dialogue_material.rs`（D95）：全部内容（原文 / 字幕 / 题目与答案 / 计划里的短文……与全部词汇）分成几部分放进开场消息，超过约 1.6 万字的部分只列编号，老师用练习工具 read_material / search_material 读；素材里的词全都记进 `dialogue_sessions.targets`、都算练习范围，按学习情况标几个优先练的（`focus`，常错 → 没记牢 → 没练过 → 掌握，数量按学习者 5–10 个，只是建议）；启动练习会话，开场这一轮思考档调到 minimal（第一句话更快出声，学生说第一句时恢复），AI 老师的开场经事件推送）, open_dialogue（记录 + pi `get_messages` + 现状；回看以前的练习时没有进程，只读库、不启动 AI）, send_dialogue_message（`request`：学生一句，或 `action` hint「提示」/ finish 挂断后「总结一下」——发给 AI 一句固定的请求（`〔学生点了` 开头），不算学生说的一句；代码按词形 / 词组算出用到了素材里的哪些词（`lemma`）记进表，并把「〔练习状态〕」（这句用到的、优先练还没用上的、已经用上的）附在这句后面交给 AI；返回更新后的记录）, stop_dialogue, end_dialogue（结束通话：停下 AI 并关掉进程，练习标为已结束、没有小结；挂断后迟到的话与提示不再收，只收「总结一下」）, close_dialogue（离开页面时关掉进程，AI 正在回答时不关）, get_dialogues（kind + refId：这份素材的练习记录）, add_dialogue_time（有效时长，每次最多 5 分钟，界面 `pages/dialogue/useActiveTime` 在页面可见、学生在说或老师在说 / 在想时计时；每交一段记一行 `dialogue_time`（089），`growth_repository::daily_time` 按它交来那天算，跨过午夜、第二天补小结的分开记）；事件 `dialogue-event`（同 `tutor-event` 格式，按 dialogueId）；会话表 `services::dialogue::DialogueHub`（与 AI 老师的 `ChatHub` 分开，会话目录 `agent/dialogue/`），底层共用 `ChatHub::start_persistent` |
| `handlers/passage.rs` | get_passage_word_candidates（`request: PassageWordSources`：单词本、学习计划都可多选，计划按取词策略 wrong / weak / recent / upcoming / mastered / learned）, get_plan_scope_counts, start_passage_planning（AI 内容规划，后台任务 kind passage_plan：一篇或拆几篇，`feedback` 让 AI 改规划，结果在 job.result，含 AI 给的调整建议 `adjustments`；离开新建页也会继续，可取消）, suggest_passage_scenes（按所选词汇本场景与要用的单词给场景建议）, start_passage_generation（后台任务，`request: GeneratePassagesRequest { base: GeneratePassageRequest, items }`：按内容规划逐篇写；base 里必用词 + AI 按场景从来源挑 `aiPick` 个，可按学习情况 `pickStatuses` 筛候选、按难度 / 常用程度 `pickDifficulty` / `pickFrequency` 挑；逐篇状态在 job.detail.items）, get_passages（按来源 book_id / plan_id、origin generated / imported 筛选）, get_passage, get_passage_words（目标词的单词资料，点词卡片用）, get_passage_word_cards / start_word_cards（不在单词本的目标词的单词卡；缺的后台补生成，kind word_cards）, add_passage_target_word（读原文时选中的词加成目标词；`form` 是选中的原文写法，记进目标词 `forms`）, delete_passage, start_question_set_generation（后台任务，`request: GenerateQuestionSetRequest`：阅读 / 听力 / 词汇练习 `mode` + 各题型数量 + 难度；三种题组各自生成、删除、统计，D53；词汇练习是全英文的词义理解题：词义配对 / 看词选释义 / 语境义 / 近义替换 / 选词完成句子，题目带 `word` 与答完才显示的 `stemZh`，D66）, get_question_set, delete_question_set, start_passage_attempt（set_id + reading / listening，可带 plan_id：计划里的短文任务）, submit_passage_attempt（必须全部作答；客观题代码判分，开放题 AI 评分）, regrade_passage_open, get_passage_statistics, get_practice_records / get_practice_stats（题组练习记录与统计，D86：`request` 按素材 / 题组 / 词汇本 / 种类 passage·clip·word_book / 练习方式 / 来源 plan·free / 状态筛；计划里做的与自由练习都算，没做完的在前；统计含平均 / 最好 / 最近成绩、成绩变化、各题组、按题型、词汇理解常错词，`services/practice_records.rs`，口径同前端 `attemptPercent`；前端 `components/PracticeHistory`（题组页签的「练习情况」、记录弹窗）、页面 `practice-records`、练习页 `attemptId` 只读回看）, analyze_sentence（`request: AnalyzeSentenceRequest`：短文 / 片段里的一句，已分析过直接返回，`refresh` 重新分析）, get_word_book_practice / prepare_word_book_practice（词汇本的词汇理解题组：读题组 / 出题前准备练习载体，之后照常 start_question_set_generation，任务归到词汇本，D69；前端词汇本详情「词汇理解」页签 `pages/wordbook-detail/WordBookVocabPanel.tsx`，题组列表与短文共用 `components/QuestionSets`）, get_clip_guide / generate_clip_guide（场景片段的内容讲解：读已保存的 / 生成并覆盖，流式增量经 `clip-guide-delta` 事件按 requestId 推送，D65）；删除短文 / 题组：没结束的计划用着时拒绝；用户修改：add / remove_passage_target_word（读原文时加、移除目标词）、suggest_passage_target_words（`request: SuggestTargetWordsRequest`：数量 / 难度 / 词频 / 来源词汇本按学习情况筛 / 补充要求，AI 从原文重新挑选，只返回建议；界面称「词汇」）→ set_passage_target_words（`request`：确认后整体替换，原有词保留标记）、update_passage_info（`request`：标题 / 难度）、update_passage_translation（改一句译文） |
| `handlers/passage_import.rs` | read_material_file（`request: ReadMaterialRequest`：txt/md/srt/vtt/docx/pdf → 清理后的纯文本，单词本提取与短文导入共用）, prepare_passage_import（确定性清理、分句、拆篇预览，不用 AI）, start_passage_import（后台任务，`request: ImportPassagesRequest { items }`：逐篇 AI 只翻译 / 起标题 / 估水平 / 挑重点词，原文不改；取消经 cancel_job）, get_passage_new_words, add_passage_words_to_book（拼读分析后入本，补上目标词 wordId）, start_material_import（PDF / 图片 / Word 交给 AI 阅读，后台任务 kind material_read，结果是导入预览（job.result）；句子带材料里的译文 `zh` 与待核对标记，`words` 为材料自带的词汇；导入时材料译文优先，D52） |
| `handlers/plan_passage.rs` | get_plan_material_candidates（新建 / 调整计划可选的全部素材：词汇本（带练习载体上的题组）+ 短文与场景片段，D69）, preview_plan_materials / create_plan_from_materials（从素材建计划：先选练什么再选素材，单词拼读的词来自任何素材——词汇本的词 + 短文 / 片段的词汇，不在词汇本的收进内部词表「素材里的词」（word_books.status hidden，不在词汇本列表里），资料从单词卡复制、单词卡补好后同步，`services/plan_materials.rs`；前端「新建学习计划」是全局大弹窗 `pages/create-plan/CreatePlanDialog.tsx`（App 级 `CreatePlanHost`，任何页面 `openCreatePlan()` 打开，建好发 `PLANS_CHANGED_EVENT` 让列表刷新，D83）+ 纯函数 `pages/create-plan/materials.ts`）, get_plan_passages, set_plan_passages（`request: SetPlanPassagesRequest`：练习内容 + 完整短文顺序 + 间隔天数；已完成的锁定）, get_today_passage_tasks, get_plan_passage_candidates（`request`：bookIds / planId，按相关度排序，含题组）, complete_plan_passage_reading（只朗读的任务“读完了”） |
| `handlers/exam.rs` | 试卷（D90）：get_exam_prototypes（原型说明与示例）, get_exams, get_exam, create_exam（`request`：标题、出卷方向、可照已有试卷的结构 `copyFromExamId`）, update_exam_direction, update_exam_info, save_exam_outline（整体替换大纲：带编号的部分 / 题组就地更新，题目在新结构下仍合格且材料没变就保留）, add_exam_question_set（已有题组按映射复制成快照）, update_exam_item（`resolved`：照原卷录入的题核对过；改了答案时交过的卷按新答案重算，`ExamAttemptService::regrade_group`）, update_exam_group（题型名称 / 作答说明 / 分值 / 参数（版式、词库、共用选项、配对选项列，作答原型不能换）；录入的听力组补原文、改插图；改了分值或参数同样重算）, update_exam_section（部分的标题 / 说明 / 限时）, resolve_exam_items（录入的题确认无误）, get_exam_source（原卷页面地址，第二个本机服务 media_server::ExamSourceServer）, delete_exam_group, delete_exam（没结束的计划用着时拒绝；删作答录音与原卷文件）；业务 `services/exam.rs`，SQL `repositories/exam_repository.rs`；试卷用着的短文 / 片段不能删 |
| `handlers/exam_ai.rs` | start_exam_planning（后台任务 exam_plan：按出卷方向写出「它的理解」与大纲，`feedback` 按意见改上一版）, start_exam_generation（exam_generate：缺的文章写进短文库，同 `key` 共用一篇，再逐组按原型出题，可只出 `groupIds`）, start_exam_analysis（exam_analyze：读样卷结构写进方向的 `sample`，不导入原题）, save_exam_recording / get_exam_recording（口语录音，`<数据目录>/exams/attempts/<id>/`）；start_exam_transcription（照原卷录入，D91，后台任务 exam_transcribe：没有 examId 时新建一份录入的试卷，原卷每页存成图放进 `<数据目录>/exams/sources/<id>/pages/`（PDF 由 sidecar `--redlark-render-pages` 渲染），先看版面再逐组照抄；有 examId + groupIds 时重新录入这几组；模型不能看图时开始前拒绝；一组都没录成时删掉空试卷）；同一份试卷有任务在跑时拒绝；录入的试卷不能规划 / 出题 / 读样卷（`ExamService::ensure_generated`）；`services/exam_generation.rs` / `exam_analysis.rs` / `exam_grading.rs` / `exam_transcription.rs` / `exam_source.rs` |
| `handlers/exam_attempt.rs` | 模拟考试：get_exam_paper（不含答案）, start_exam_attempt（有没交卷的就接着考；`planId`）, save_exam_responses（逐题与各部分用时）, submit_exam_attempt（客观题当场判分，有写作 / 口语时提交后台评分 exam_grade）, regrade_exam_attempt, get_exam_attempt（交卷后带答案与评语）, get_exam_attempts, discard_exam_attempt, delete_exam_attempt；计划里的模拟考试：get_plan_exams, get_exam_plans, get_today_exam_tasks, add_exam_to_plan, remove_exam_from_plan（`services/exam_attempt.rs`、`plan_exams.rs`） |
| `handlers/agent_settings.rs` | get_agent_settings / update_agent_settings（任务模型、批量分析每批词数与并发、AI 等待上限） |
| `handlers/prompt_profile.rs` | get_prompt_profile / update_prompt_profile / apply_prompt_preset / preview_prompts（学习者档案与各任务补充要求，见 §6） |
| `handlers/lan.rs` | get_lan_status, update_lan_settings（`request`：enabled / alias，存 `app_settings` 的 `lan.settings`，`services/lan_settings.rs`）, get_nearby_devices, refresh_nearby_devices, add_device_by_address（组播不通时按「IP[:端口]」添加）, start_pairing（返回两边核对的 6 位数，结果经 `lan-pairing-result` 事件）, confirm_pairing（发起方确认数字一致；两边都确认才保存配对）, cancel_pairing, respond_pair_request（别的设备发来的请求经 `lan-pair-request` 弹出 App 级 `components/LanPairRequest`）, get_pending_pair_requests, get_paired_devices, unpair_device（对方在线时一并通知它删除）；变化事件 `lan-nearby-changed` / `lan-paired-changed`；start_lan_transfer（`request`：fingerprint + items（word_book / passage / video / clip / plan）+ includeProgress / includeSourceVideo；后台任务 lan_send，入口是各素材与计划 ⋯ 菜单 / 多选栏的「发送到其他电脑…」，App 级 `components/SendToDevice`）, respond_transfer_offer（收到的发送经 `lan-transfer-offer` 弹出 `LanTransferOffer`，每次都要确认；接收是后台任务 lan_receive，结束事件 `lan-transfer-closed`）, get_pending_transfer |
| `handlers/system.rs` | get_system_logs, get_log_level / set_log_level（最低记录级别）, open_log_folder, open_data_folder, get_startup_status（启动失败原因，见 §4.3） |
| `handlers/updater.rs` | check_for_update（`trigger` auto / manual 只用于日志；依次读阿里云 OSS 香港镜像与 GitHub Releases 的 latest.json，每个地址最多 15 秒，每个地址的结果与原因各记一行 UPDATE 日志；镜像在 Release 发布后由 `.github/workflows/mirror.yml` + `scripts/mirror-release.mjs` 同步，结构与 GitHub 下载地址一一对应；开发版可用 `PINDU_UPDATE_ENDPOINT` 覆盖地址）, install_update（`on_progress: Channel<UpdateProgress>`，内置公钥验签；镜像下载失败改从 GitHub 下同名文件；30 秒收不到数据算断；日志记来源、大小、用时、平均速度，慢时每 30 秒一行进度；有 agent 任务在跑时拒绝，开始安装后 `agent::session` 不再启动新 sidecar；失败可直接重试）, restart_app。前端 `UpdateWatcher`（App 级：自动检查 + 菜单）/ `UpdateBanner`（AppShell 顶栏下与启动错误页） |
| `handlers/video.rs` | get_media_tools_status / set_ffmpeg_dir（视频组件）, find_video_subtitles（选好视频后自动找字幕：旁边的同名字幕文件（含 `.en` / `.chs` 后缀）、视频自带的文字字幕轨道（导出到缓存）；英文建议做字幕、中文做第二字幕，`services/subtitle_discovery.rs`）, start_video_import（后台任务：复制 → 读信息 → 不能直接播放时转 720p 代理 → 波形与缩略图；字幕在命令里先解析；没有字幕时 `recognize`：之后在 media 队列里识别字幕 kind video_recognize，识别完再整理，D61）, start_video_recognition / set_video_subtitles（补上字幕，`replace` 时换掉已有的：重新识别 / 换成字幕文件；识别、整理、规划、切分进行中拒绝）, get_speech_models / set_speech_model / start_speech_model_download / delete_speech_model / import_speech_model（识别模型：base.en / small.en（默认）/ medium.en，选用的存 app_settings `speech.model`，下载是后台任务 speech_model_download，断了接着下（Range），也可从文件导入（校验 sha256），`services/subtitle_recognition.rs`）, set_speech_source / test_speech_sources（模型下载来源：auto 先试 HF 国内镜像、魔搭社区，最后 Hugging Face 官方；存 `speech.source`；测试各来源能否连上与速度）, get_videos, get_video（含字幕条、规划草稿、缩略图、已切出的短片）, get_video_peaks, rename_video, save_video_plan（按 planId 自动保存；规划 / 切分进行中拒绝）, create_video_plan / rename_video_plan / delete_video_plan（一个视频多个规划，删规划保留已切片段）, set_video_subtitle_offset（字幕纠偏）, 整理字幕（AI 断句、补中文）：导入时自动对整部启动（kind video_translate，与转码并行），AI 规划不等整理（还没断句的按标点推断整句，没整理完时另起整理任务接着做），切分任务开始前先等正在进行的整理做完，再对还没整理的补一次（`video_translate::prepare_before`，失败不影响主流程）；用户可在「字幕」里 start_video_reorganize（重新整理：去掉断句判断，英文与已有中文保留，对整部重新整理）, start_clip_refresh（字幕变了以后，按现在的字幕更新句子跟不上的场景片段（get_video 的 `clips[].outdated`，`video_processing::outdated`），后台任务 video_refresh：只换逐句英文 / 中文 / 时间，片段、标题、标签、题组、计划保留，D64）, get_clips（视频库「片段」）, suggest_video_requirements（AI 读字幕给切分要求建议）, start_video_plan（AI 规划写进 request.planId，后台任务）, start_video_processing（planId：按这个规划精确切分并逐段存成短文，后台任务，按段可续；起止与已有短片相同的不重切）, get_passage_video（短文详情播放短片）, delete_video（连同短片短文，计划还在用时拒绝）, delete_video_source |
| `handlers/pronunciation.rs` | get_pronunciation_status（含设置）, update_pronunciation_settings（「设置 → 朗读与发音」：开关、评分严格程度 auto / lenient / standard / strict，存 app_settings `pronunciation.settings`，`services/pronunciation_settings.rs`）, start_pronunciation_model_download（后台任务 pronunciation_model）, delete_pronunciation_model, assess_pronunciation（`request`：要读的文字 + 16kHz 单声道 16 位 PCM base64 → 每个词 / 每个音的分数与「听起来像」、明显读成常见读偏的 `likelyConfused`；带 `context`（计划）时同时保存进 `pronunciation_attempts`；模型没下载时 NOT_FOUND）, get_pronunciation_overview（planId：跟读次数、平均分、常读不准的音，计划详情「统计分析 → 发音」））, assess_shadowing（影子跟读的整段录音：把台词对到录音上（`pronunciation::align::align_audio`，超过 3 分钟按句子分段对齐），逐句给出说的位置与每个词说没说出来（对上的音像不像 + 那段有没有说话的音量），不逐音打分；场景片段「跟读」页签的影子跟读用，`pages/passage-detail/clip/useShadowing.ts`）；界面：单词拼读「看 · 说」的 `components/SayCheck`（卡片底部的跟读框代替输入框、右边大按钮是「跟读」（回车也是），读过关自动盖住进入「盖 · 写」，连续 3 次没过关才能不读直接写，不自动开麦；三档 / 分数与拼读块标色，换算在 `utils/pronunciation.ts`）；评估状态共用 `hooks/usePronunciation`，句子逐词标色 `components/SayText`（短文朗读「读完一句自动跟读」、场景片段的逐句跟读；原文 / 台词每句后面、分析图标左边的「跟读」`useSentenceSay`） |
| `handlers/dictation.rs` | 语音输入（说话代替打字，`src/dictation.rs`，SenseVoice-Small 本机识别、中英文都认）：get_dictation_status, start_dictation_model_download（后台任务 dictation_model）, delete_dictation_model, transcribe_speech（`request`：录音 + language zh / en；没说话为空字符串，模型没下载时 NOT_FOUND）；前端 `components/MicButton`（AI 老师输入框说话、开放题用英语说） |
| `handlers/setup.rs` | 首次使用设置向导（`.claude/work/setup-guide/`）：get_setup_status（AI / 朗读 / 本机模型 / 学习者是否就绪 + 向导记录 `app_settings` 的 `setup.guide`）, update_setup_record, connect_ai_service（国内四家预设 `services/provider_presets.rs` 一键连接：存密钥 → 读模型列表 → 挑模型 → 测试 → 设为默认；先用内存里换了新密钥的配置读模型列表、真实测试，都通过了才保存并设为默认，失败按原因返回（`provider_errors.rs`）、什么都不写，同时只连一个，`services/setup_ai.rs`）, connect_speech_service（豆包 API Key：用内存里换了新 Key 的配置真实合成一个词，通过了才保存）；前端整窗页面 `setup`（`pages/SetupPage.tsx` + `pages/setup/`），`SetupGate` 在向导没结束过且没连 AI 时首次进入；带 `step` 时只设那一屏，设好或跳过回到 `returnTo`（它还打不开时回到 `backTo`，即弹出引导时所在的页面）。设置现状的全局缓存 `hooks/useSetupStatus`；首页与设置页顶部的「完成设置」清单 `components/SetupChecklist`（首页可「不再提示」）。没连 AI 服务：`AppError::AiNotConfigured`（码 `AI_NOT_CONFIGURED`，`get_model_config` 没有默认模型 / 没填密钥时返回），AI 后台任务的 `start_*` 提交前 `handlers::ensure_ai` 当场检查；前端 `api/client.ts` 收到这个码派发 `NEEDS_AI_EVENT`（后台自动调用的 `refresh_growth_note` / `start_word_cards` 除外），App 级 `components/NeedsAiSetup` 弹出「需要先连接 AI 服务」→ 向导连接 AI 一屏、连好回到原处；整页靠 AI 的页面（新建短文、导入材料、新建试卷、对话练习）在 `App.navigate` 先检查（`useSetupStatus::needsAi / canOpen`），没连时不进页面、连好后直接进去 |
| `handlers/tts.rs` | get_local_tts_status / start_local_tts_download（后台任务 local_tts_model）/ delete_local_tts_model（本机朗读声音，`src/local_tts/`）, text_to_speech（`style`: word / sentence → 固定语音指令，参与缓存键）, get_tts_voices（预置英文音色）, get_default_tts_voice（默认音色经 update_tts_config 设置，允许自定义音色 ID）, clear_tts_cache, get_tts_cache_stats, get_tts_config（返回 `TtsConfigSafe`）, update_tts_config（`request: UpdateTtsConfigRequest`）, get_tts_preferences / update_tts_preferences（朗读偏好：句子风格预设 teacher / natural / story / news / custom、音调、音量、声音来源 `engine` 与本机音色 `localVoice`，存 app_settings 的 `tts.preferences`；本机声音只认音量与慢速）；单词与句子朗读都指定 `explicit_language: en`，风格变成英文语音指令（只对 2.0 音色生效），风格、音调、音量计入缓存键 |

`handlers/mod.rs` 用 `pub use xxx::*` 全部重导出，所以 `lib.rs` 里可直接写命令名。**新增命令必须在 `lib.rs` 的 `generate_handler!` 里注册**，否则前端 invoke 报 "command not found"。

### 4.3 数据库

启动流程（owner `startup.rs`）：`AppDirs::resolve`（发布版 `<系统数据目录>/com.redlark.pindu-app/`；debug 构建 `com.redlark.pindu-app-dev/`；环境变量 `PINDU_DATA_DIR` 覆盖）→ `connect(<数据目录>/vocabulary.db)` → 对账 `_sqlx_migrations`（上次升级未完成、数据库来自更新的版本、已执行迁移被改过 → 不动数据、返回 `StartupFailure`）→ 有待执行迁移时先 `VACUUM INTO` 备份到 `backups/`（保留 5 份；备份失败不升级）→ `MIGRATOR.run` → `app.manage(pool)`。窗口立即显示 `index.html` 里的启动画面（样式内联在 index.html，前端代码加载前就能画出；`utils/bootSplash.ts` 更新进度、就绪后淡出），数据库在后台打开，阶段（opening / backing_up / upgrading / ready / failed）记在 `startup::StartupState`，`StartupGate` 轮询 `get_startup_status` 显示进度。任何失败都不 panic、不建新库：前端 `StartupGate` 只显示错误页；命令入口（`lib.rs` 的 invoke_handler → `startup::command_guard`）在数据库没打开时拒绝需要数据库的命令（返回 `DATABASE_ERROR`），只放行错误页、日志、更新与退出用的命令（`AVAILABLE_WITHOUT_DATABASE`）。`delete_database_and_restart` 删除前也先备份。发布版用 `tauri-plugin-single-instance` 保证只运行一个实例。
外键是开启的（sqlx 默认 `foreign_keys = ON`），schema 中的 `ON DELETE CASCADE` 生效：删除计划/日程会连带删除单词关联、练习会话与作答记录。

当前有效表（迁移 001–088 之后）：
`word_books`（界面上叫「词汇本」，D45）· `words`（条目可以是单词或词组：`kind` word / phrase 由内容决定（带空格为词组），`phrase_type` 短语动词 / 固定搭配 / 习语 / 固定短语，`separable` 能否拆开，064；词组在原文里的位置按目标词的 `forms`（AI 标注 / 划选的原文）或「连着出现、可变形」匹配，词形由词形库判断，Rust `lemma.rs` 与 `shared/lemma` 同一实现，D47）· `word_examples`（单词例句，一对多，`sort_order` 0 为最简单的一句；`words.example_sentence/translation` 为 040 遗留列，041 起不再读写） · `tags` / `material_tags`（素材共用标签：kind word_book / passage / video + ref_id，删除素材时触发器清理；060 由 theme_tags 迁来，062 去掉图标，标签只有名字）· `study_plans` · `study_plan_words` · `study_plan_schedules` · `study_plan_schedule_words` · `study_plan_status_history` · `study_sessions` · `study_statistics`(遗留) · `study_timer_records` · `study_pause_records` · `practice_sessions` · `word_practice_records` · `practice_pause_records` · `ai_providers` · `ai_models` · `app_settings`（键值设置：AI 任务模型、批量参数、学习者档案）· `tts_cache` · `volcengine_tts_config` · `elevenlabs_config`(遗留，035 起不再读写) · `categories`(001 遗留) · `passages`（短文，独立素材：正文 + 逐句翻译（句子带 paragraph 段落标记）+ 目标词；`origin` generated AI 写的 / imported 导入的材料，`source_label` 文件名，057；`word_book_id` 不为空的是词汇本的练习载体（074，D69）：没有句子与目标词，只挂这个词汇本的词汇理解题组，不进短文库 / 统计 / 计划的短文候选，出题材料取词汇本的词与例句，`services/word_book_practice.rs`；074 注释里写的 origin 'word_book' 未采用，origin 仍是 generated）· `passage_sources`（来源：单词本 / 计划，`ref_id` 无外键，删来源不删短文）· `passage_question_sets`（题组，一篇短文可多套；`mode` reading / listening：阅读、听力题组各自独立，计划任务与作答跟着各自的题组，068）· `passage_questions`（挂题组）· `passage_attempts`（按题组作答，口径独立于单词拼读）· `study_plan_passages`（计划里的短文任务：短文 + 题组（空 = 只朗读）+ reading / listening / vocab + 排期日期 + 完成时刻，056；一篇可有几项，072 / 073；只朗读的任务记下朗读时长 `read_ms`，计入练习时长，078；`study_plans.practice_content` words / passages / both、`passage_interval_days`）。`videos`（视频库：文件在 `<数据目录>/videos/<id>/`，表里只存文件名；`cues` 带时间的字幕 JSON、`plan` 已不用（061 迁到 video_plans）、`plan_suggestions` AI 规划的要求建议、`status` importing / ready / processing / done / failed，059）· `video_plans`（一个视频多个切分规划：名字 + 草稿 JSON，061）· `video_clips`（切出的短片，一段对应一篇短文，`passage_id` 级联，`plan_id` 来自哪个规划（删规划置空）；短文句子 JSON 带 `startMs` / `endMs`，相对短片开头）。`passage_words`（短文词索引：每篇的小写词与它们的原形（词形库还原，066 起）+ 目标词 key，写短文时同事务维护，没有索引的短文查询时补齐；单词 ↔ 素材查询只走它，060）。`word_cards`（单词卡：短文里不在单词本的目标词的学习资料，按小写单词一份，批量拼读分析生成，`services/word_cards.rs`，063）。`passage_guides`（场景片段的内容讲解：AI 生成的 Markdown，一个片段一份，071，`services/clip_guide.rs`）。`sentence_analyses`（句子分析：句式、成分、语法点、交际功能、词组、发音要点的 JSON，按句子文字（小写、空白归一）一份，各短文共用，`services/sentence_analysis.rs`，065）。`lan_devices`（局域网里配对过的设备：对方证书编号、名字、系统、最后地址与在线时间，069；配置类，「清空选中的表」不能清）。`videos.subtitle_offset_ms` 字幕纠偏（060，`VideoRow::cues()` 唯一换算点）。切片短文的来源「视频」由 video_clips 推导，不写 origin；界面上切片只在视频库，短文库与短文统计不含切片（`PassageRepository::list` 默认排除），两者在学习计划里组合。`word_progress`（每个词的成长：按小写单词一行，第一次学过 / 第一次学会（拼写记忆等级到掌握，「我已掌握」跳过的不算）的本地日期，只增不减，删计划不删；练习更新记忆等级时与点「我已掌握」时写，`repositories/growth_repository.rs`，079，D87）。`badges_earned`（到过的徽章级：`<徽章>_<级>`、得到的日期、看过的时刻，080，D88）。`word_explanations`（讲解缓存）已在 058 删除：讲解每次实时生成（D31）。`exams` / `exam_sections` / `exam_groups` / `exam_items`（试卷 → 部分 → 题组 → 小题；题型名称、原型参数、材料、评分标准、分数换算都是 JSON，`status` draft / ready，题组 pending / ready / failed，081）· `exam_attempts` / `exam_responses`（作答与逐题作答，逐题存库所以能接着考，081）· `study_plan_exams`（计划里的模拟考试：试卷 + 日期 + 完成，083；计划自动完成也等它，学习活动计入计划内的交卷）。084 加照原卷录入的列（D91）：`exams.origin` generated / transcribed、`source_note`、`source_pages`，`exam_groups.pages` / `figures`，`exam_items.label`（原题号）/ `figure` / `answer_from`（paper / ai / user）/ `doubt`（待核对）；原卷文件在 `<数据目录>/exams/sources/<id>/`（`services/exam_source.rs`）。`material_tags` 在 082 重建，kind 加 `exam`。088 加 `exam_attempts.listen_plays`（听力材料已播遍数 JSON：短文编号 → 遍数，保存时只增不减、不超过该组上限，只收这份卷子听力部分的材料）。086 加 `exams.time_limit_sec`：试卷的考试时长（整张卷子一个倒计时，为空不限时；保存大纲时各部分都有限时就照总和定下，部分的 `time_limit_sec` 不再参与计时）。`dialogue_sessions`（对话练习：一次一行，pi 会话 id 为主键；素材 kind（passage / word_book / video / exam / plan，089 重建表放开）+ ref_id 无外键、开始时的名字；目标词、学生用到目标词的记录（代码匹配，AI 的评价写在记录上）、学生说的每一句、AI 留的卡片 / 值得记下的词 / 小结（JSON）、有效时长、状态 active / completed，085，D92；改动经 `services::dialogue` 的一把锁串行读改存）。`growth_archive`（成长归档，087，D93：练习时长、读完的短文、题组成绩、跟读、对话等计入成长与徽章的记录在删除或清零前由触发器原样留一份（来源 + 原编号 + 完成时刻为主键，不重复），统计时与现有记录合计，所以重新学习、删计划 / 短文 / 题组后累计数不倒退；词汇题答对的词交卷时由触发器写进 `word_progress`；重建这些表时触发器必须在同一迁移里重建，`archive_triggers_exist` 测试兜底）。
`tts_providers` / `tts_voices` 已在 030 删除；TTS 自 035 起为火山引擎豆包（单行配置 `volcengine_tts_config`，鉴权 API Key 或 AppID+Access Token，资源 ID 为空时按音色推断）。性能索引见 032；033 刷新种子模型（只改仍为种子原值的行）；036 把种子提供商收敛为 OpenRouter / MiniMax / 月之暗面 / DeepSeek（034 的火山方舟仅在未配置时移除）。

**单词本生命周期**：状态只有 `normal`（正式）/ `draft`（草稿，不能用于计划）；删除为软删除（`deleted_at`），在列表“已删除”里可恢复（`restore_word_book`）。被草稿 / 待开始 / 进行中 / 已暂停的计划使用时不能删除或转草稿。列表的单词数与关联计划数在查询时实时计算。删除单词会在同一事务里把它从所有计划移除并重算日程计数（`services/word.rs::delete_word`）。

**练习统计口径**（唯一 owner：`repositories/practice_metrics.rs`）：一次答对率只看每步首次 learn 作答；“本次通过” = 某已完成会话中首答全对（新词三步、复习词只考第三步）且当轮小测第一次没写错，结果页、日程完成数、日历、热力图同一口径；“掌握” = 记忆等级 `study_plan_words.srs_box ≥ 4`（自适应复习，见下），决定计划自动完成；“已学” = `srs_box ≥ 1`（练过一次；进度条浅色段、首页已学单词），进度条深色段是掌握；学习活动（`ACTIVITY_CTE`：单词拼读 + 计划里的短文作答 / 只朗读）决定学习日、连续学习、练习时长与热力图；时长用有效时长（不含暂停）；计划周期每天一格（`get_study_plan_statistics.days`：开始到结束的自然日，含巩固期，一天的单词与短文任务都完成才算练完）；日期按本地日期（`DATE(x, 'localtime')`、前端 `utils/datetime.ts::localToday`；时间约定见 §7.5）。日程 `status = 'completed'` 表示**练完**（有已完成会话），本次通过数是 `completed_words_count`；“该练哪个日程”统一用 `pickPracticeSchedule`。

**练习方法与熟词**（D70 / D72，075 / 077）：`study_plans.practice_mode` sprint 突击 / standard 标准（新计划默认）/ thorough 长期记忆（界面名，原「扎实」；已有计划，即下面的原规则）。新建计划只选练习方法 + 计划天数（`plan_days`，排程入口 `study_planning::build_period_schedule`）：标准由用户定整个周期（1–365 天），最后约两成天数只复习（`standard_review_tail`），复习间隔 1/2/4/7/14 天（`srs::STANDARD_INTERVALS`）且不超过结束日，到结束日自动完成（`srs::finish_expired_periods`）；长期记忆固定 3 周 / 1 个月 / 2 个月 / 3 个月（最后 11 天巩固，每天最多 50）；突击就是一天（后端仍接受 1–7 天）。新建页选日期：标准是日期范围、突击选哪天、长期记忆选开始日 + 周期，开始日可以是以后（`plan_materials::start_date_of`）；名称与说明建好后由 AI 起（「准备学习计划」里的 `plan_naming`，`services/plan_naming.rs`，学习者改过的不覆盖，D78）。天数记在 `study_plans.study_period_days`，设置页与 AI 老师经 `set_plan_period`（`PlanPaceService::set_period`，可同时换方法）修改；重排（追加词汇本、取消跳过等）对标准 / 突击守住天数（`plan_pace::period_daily`），调整素材练习按剩下的天数自动分；前端共用的选项与说明在 `utils/planMethod.ts`（D77）。做题与朗读均匀分到这些天里，项多时每天几项（`plan_passages::spread`，`study_plans.passage_per_day`，077）；学习顺序取设置里的默认。标准：新词第一步首次写对就过（后两步记 `skip`，算首答对），写错才补后两步，当轮小测只考写错过的；一次就对的新词从 2 级开始；等级 1–2 且没答错过的复习词认读（`recognize`，看英文选中文意思）。突击：几天学完（`build_sprint_schedule`，每天词数不受 50 上限、没有巩固期），学完直接 4 级，不同步复习。首答口径（正确率、本次通过、日程完成数）把 learn / skip / recognize 都算首答。跳过（界面「我已掌握」，代码里叫 known / 熟词）：`study_plan_words.known_at`，练习卡片主按钮右边的「我已掌握」或计划单词列表多选标上，记忆等级置 5（只为计划能完成）、从还没练过的日程拿掉并重排（`plan_pace::set_known`），可取消；练习里点的（带 `sessionId`）把本次没作答的步骤记为免做（`skip`，算首答对，`plan_pace_repository::record_known_in_session_conn`），所以成绩、通过与掌握照常算它，另给 `skipped_words`（计划统计）/ `skipped`（记忆概况）/ 结果的 `known_words` 标出跳过了多少（D73）。规则在 `srs::next_state_in`、`practice::review_mode_of`，队列在 `utils/practiceQueue.ts`（`quick`）。

**学习计划排程与复习**（D20，规则 owner：`services/study_planning.rs` 新词排程、`services/srs.rs` 记忆等级）：用户只选每天新词数 + 开始日期；预排日程只有新词日，周期 = 学新词天数 + 11 天巩固。复习按 Leitner 记忆等级（间隔 1/3/7/14/30 天，答对升级、答错回 1 级，以实际练习日期为基准）每天动态放进**今天**的日程（`srs::sync_today`，在开始练习、今日日程、日历、计划日程列表前调用；过期未练的复习条目自动清理）；复习词只做第三步。全部单词掌握时计划自动完成。记忆等级只由一个日程第一次完成的练习更新，之后再练这一天是加练（`PracticeResult.extra`），不改记忆等级（D75）；「继续学习」只做今天该做的（`hooks/usePlanPractice.ts::startPlanPractice` → `utils/planToday.ts::nextStepOf`），今天做完了打开计划详情，不悄悄开再练；做完一项「下一项」接着做（`components/TodayNext`），练习顶栏是今天的步骤条（`components/TodayStepper`，D74）。

**计划里的短文**（D29，规则 owner：`services/plan_passages.rs`）：练习内容 words / passages / both；只练短文的计划没有单词本与日程。短文来自短文库，任务 = 短文 + 一套题组（空 = 只朗读，点「读完了」完成）+ 阅读 / 听力 / 词汇练习；一篇短文可以排几项练习（不同题组，界面按「阅读 / 听力在前、词汇练习在后」展开，只朗读与题组互斥；073 起唯一键是计划 + 短文 + 题组，D68），任务从开始日起每 N 天一项（默认 2），到期没完成的留在今日任务；完成 = 计划内一次同题组同方式的作答完成，日期 / 题组 / 方式随之锁定；计划的「短文 x / y 篇」按篇数，一篇的几项都完成才算这篇完成。缺题的练习可以先排上「等待出题」（`awaiting_set`，076，D71）：建计划 / 改安排后后台按默认题量出题（`passage_rules::default_spec`、`handlers::plan_passage::start_awaiting_question_sets`），出好的题经 `PlanPassageRepository::attach_set_conn` 自动挂到所有在等这篇这种方式的任务上；等题时不能练、不算只朗读，失败可从计划详情重新出题（`start_plan_question_sets`）。开始、重新学习、暂停后继续、改短文时 `reschedule_conn` 重排没完成的（已开始的计划不早于今天）；结束日取单词结束日与最后一篇短文中较晚的；自动完成 = 单词全部掌握（没有单词视为满足）且短文全部完成（`try_auto_complete_conn`，单词拼读与短文作答共用）。重新学习时任务回到未完成，计划内的作答转为自由练习。

**学习计划状态**：`study_plans.unified_status` 是唯一权威字段（`Draft | Pending | Active | Paused | Completed | Terminated | Deleted`，PascalCase 字符串）。`status`(normal/draft/deleted) 保留兼容，`lifecycle_status` 已删除（Rust 返回类型里不再有这个字段）。前端可用操作由 `src/types/study.ts` 的 `getAvailableActions` 给出，状态文案与徽章配色的唯一来源是同文件的 `PLAN_STATUS`。后端所有状态变更都走 `StudyPlanRepository::transition_conn`（事务内校验当前状态 + 条件更新 + 写状态历史，同步旧 `status` 列）；自动流转：待开始的计划第一次练习时转进行中（开始时日程整体平移到从当天开始），全部单词掌握时自动完成（`services/practice.rs`）。暂停 / 继续：暂停期间不能练习、不同步复习、不算逾期；继续时暂停起之后未练的日程与复习到期日按暂停天数顺延。删除为物理删除（级联删除日程与练习）。界面上不再有“编辑 → 草稿 → 发布”：名称 / 描述随时可改；每天新词数与追加单词本在详情页「设置」就地生效（`services/plan_pace.rs`：只重排没练过的日程里的新词，已练日程、复习条目与 srs_* 不动）；练过的计划不会被开始 / 重新发布平移日程（`start_now_conn` 只平移从未练习的计划）。重新学习保留日程并平移到今天。

### 4.4 AI（agent harness）与进度

- **所有 LLM 功能都经内置 agent harness（pi sidecar）执行**，旧的 async-openai 直连实现已删除（DECISIONS D12）。设计 `docs/agent-harness/DESIGN.md`，决策记录 `docs/agent-harness/DECISIONS.md`（新决定**追加**一条 Dxx）。
- 任务（`src-tauri/src/agent/tasks.rs`，通用 `run_task` / `run_task_cancellable`）：

  | 任务 | 提示词 | 工具 | 调用方 |
  |---|---|---|---|
  | 提词 | `extract_words.md` | `tokenize_text` + `submit_words` | `services/word_extraction.rs` |
  | 批量拼读分析 | `phonics_batch.md` | `submit_phonics`（自带校验，退回重交） | `services/phonics_analysis.rs` |
  | 学习计划排序 | `study_plan_order.md` | `submit_learning_order` | `services/study_plan_generation.rs::order_plan`（计划建好后的后台任务）→ `services/plan_pace.rs::reorder_open` 重排还没练过的日程（D13、D54） |
  | 单词讲解 | `word_explain.md`（medium 思考档） | 无（`-nt`，输出 Markdown 正文 + 末尾推荐追问，流式） | `services/word_explanation.rs`（每次实时生成，不落库；追问拆分与流式闸门在 `agent/follow_up.rs`） |
  | AI 老师答疑 | `word_tutor.md` | 无（`-nt`，简短回答 + 末尾推荐追问，流式） | `services/word_tutor.rs`（带单词资料、前端传来的当前讲解、最近 12 条对话；已问过的问题不再推荐） |
  | 按描述生成单词 | `generate_words.md` | `submit_generated_words` | `agent::tasks::generate_words`（命令 generate_words_from_intent） |
  | 例句补充 / 重新生成 | `word_examples.md` | `submit_examples`（与拼读例句同一套校验） | `services/word_examples.rs` |
  | 短文：内容规划 | `passage_plan.md`（medium 思考档） | `submit_passage_plan`（必用词都分到、篇数上限；可带 3–4 条调整建议 `adjustments`；Rust `passage_rules::plan_from_submission` 再校验） | `services/passage.rs::plan`（后台任务 start_passage_planning，可取消） |
  | 短文：场景建议 | `passage_scene_suggest.md`（low 思考档） | `submit_topic_suggestions`（通用的「给建议」工具：4–6 条、长度、不重复） | `services/passage.rs::suggest_scenes`（命令 suggest_passage_scenes） |
  | 短文：写短文 | `passage_generate.md` | `submit_passage`（必用词全用上、`chosen_words` 来自候选池且出现在正文、篇幅；Rust `passage_rules::passage_from_submission` 再校验） | `services/passage.rs::generate` |
  | 短文：出阅读理解题 | `passage_questions.md` | `submit_questions`（各题型数量与请求一致、空位是原文里的词、判断题对错都有；Rust `questions_from_submission` 再校验） | `services/passage.rs::generate_question_set` |
  | 短文：出词汇练习题 | `vocab_questions.md`（medium 思考档） | `submit_vocab_questions`（各题型数量、句子用到这个词、正好 4 个选项、正确释义不用这个词本身；配对按组 4–8 个词 + 0–2 条多余定义，选词填空要有空、答案是这个词；Rust `passage_rules::vocab_questions_from_submission` 再校验：只留这篇的词汇，用原文句子时记下句子序号） | `services/passage.rs::generate_question_set`（mode vocab，D66） |
  | 短文：开放题评分 | `passage_grade.md` | `submit_grade`（0–4 分 + 评语 + 改进示例） | `services/passage.rs::grade_open` |
  | 素材阅读（非文本素材，D52） | `material_read.md` + skills（`prompts/skills/*/SKILL.md`，运行前写到数据目录、`--skill` 加载；带 skills 的任务自动开放 pi 的 `read`，sidecar 限定只能读 skill 目录——pi 只在 read 可用时把 skills 写进提示词） | `list_material` / `read_pdf_text` / `view_pdf_page` / `view_image` / `read_text`（只读、只能访问本次工作目录；模型不能看图时看图工具提示改用文字，pi 自己退化）+ `submit_material`（Rust `material_read::content_from_submission` 按文字层核对原文、词组须在句中、词汇去重） | `services/material_read.rs`（工作目录准备、能否看图、核对）；sidecar 工具在 `agent/src/tools/material.ts`（PDFium WASM） |
  | 短文：导入材料翻译 | `passage_translate.md` | `submit_translation`（只收逐句译文 + 标题 + 水平 + 重点词；条数 / 编号校验；Rust `translation_from_submission` 再校验，英文以请求为准） | `services/passage_import_service.rs::import`（预处理在 `services/passage_import.rs`，docx / pdf 取文字在 `passage_import_files.rs`） |
  | 短文：重新挑选目标词 | `passage_target_words.md` | `submit_target_words`（格式、释义、去重、≤20；Rust `passage_rules::vocab_from_submission` 只留原文里出现的，与导入重点词同一套） | `services/passage.rs::suggest_target_words`（来源词汇本里原文也用到的词优先） |
  | 视频：规划场景切分 | `video_plan.md`（medium 思考档） | `submit_video_plan`（字幕编号范围有序不重叠、字段齐全；Rust `video_plan::segments_from_submission` 换成毫秒、留余量、重点词只留字幕里出现的） | `services/video_plan.rs`（后台任务；长字幕按约 15 分钟分块，3 块并行，`chunk_cues`）；切分处理缺中文 / 标题 / 重点词时复用 `passage_translate` |
  | 视频：整理字幕（断句 + 翻译） | `subtitle_prepare.md`（low 思考档） | `submit_subtitles`（条数、编号） | `services/video_translate.rs`（导入时自动对整部启动，规划时没整理完则另起整理任务、切分前补没整理的；结果写进 cues 的 `join` / `zh`；断句规则与兜底在 `services/sentences.rs`） |
  | 视频：切分要求建议 | `video_plan_suggest.md`（low 思考档） | `submit_plan_suggestions`（4–6 条、长度、不重复） | 命令 suggest_video_requirements（字幕均匀取样约 250 条 `video_plan::sample_cues`；结果存进规划草稿 `VideoPlan.suggestions`，refresh 换一批） |
  | 句子分析 | `sentence_analyze.md`（low 思考档） | `submit_sentence_analysis`（主干不合格才退回：成分照抄原句且有序；附加项不合格的直接去掉不退回：词组须是多词原形、发音要点与语法引用须出自原句；Rust `sentence_analysis::analysis_from_submission` 再校正） | `services/sentence_analysis.rs`（命令 analyze_sentence，按句子缓存；用「讲解」的任务模型；面板看一句时后台先分析下一句）；AI 老师可围绕一句答疑（`WordTutorRequest.sentence`，`messages/sentence_tutor.md`） |
  | 场景片段讲解 | `clip_guide.md`（medium 思考档） | 无（`-nt`，Markdown 正文，流式） | `services/clip_guide.rs`（命令 generate_clip_guide；拆书式精讲：全貌 → 逐段讲清内容，背景 / 句式 / 词汇 / 听力难点穿插在讲到的地方 → 回顾；一个片段一份存 `passage_guides`，「理解」页签打开时没有就生成；用「讲解」的任务模型，D65） |
| 词汇本：词汇需求建议 | `vocab_topic_suggest.md`（low 思考档） | `submit_topic_suggestions`（4–6 条、长度、不重复） | 命令 suggest_vocab_topics（场景描述 + 已有单词节选；用「提取」的任务模型；前端按词汇本 + 场景缓存） |
| AI 老师独立对话（D55） | `tutor_chat.md` + skills（`prompts/skills/tutor-*`：词汇本、短文与题组、学习情况、读材料、模拟试卷） | `ask_user`（pi 扩展 UI 提问）、素材阅读的只读工具（读对话资料夹）、拼读 MCP 服务 `mcp__pindu__*`（`src/mcp/`：rmcp streamable HTTP，127.0.0.1 随机端口 + 令牌；工具按业务域分文件 `mcp/tools/{words,passages,plans,videos,study,organize,exams}.rs`，覆盖除系统设置外的大部分业务（106 个，其中试卷 24 个、对话练习 3 个，以界面操作逐项盘点；常用 18 个直接声明，其余按需加载：pi 的 deferred + 内置 tool_search）——词汇本与单词、短文与题组、题组练习记录、学习计划与今天（含计划里的模拟考试）/ 统计（成长、徽章、首页观察）、视频与场景片段、试卷与模拟考试成绩、标签、后台任务、发送到已配对的电脑、`open_page` 打开页面（计划里的题组 / 考试带 `plan_id` 才算进计划）；对话练习的记录、小结与推荐（`mcp/tools/dialogues.rs`：dialogue_records / dialogue_summary / suggest_dialogue，只读；`open_page` 的 `dialogue_practice` 带 kind + id，回看带 dialogue_id），练习本身另有自己的工具服务；见 `.claude/work/ai-tutor/mcp-coverage.md`；写入走同名命令与后台任务；标 `destructive_hint` 的（删除、结束计划、移出单词、停止任务）由 sidecar 的 pi `tool_call` 处理器先 `ctx.ui.confirm`，取消即 block；结果 `structuredContent.redlark` 由 sidecar 扩展挪进 details，给界面显示步骤与收进来的素材；每个工具多一个必填参数 `reason`（模型写给学习者看的这一步意图，执行前去掉，`mcp/reason.rs` / `agent/src/tools/reason.ts`））；第一轮后用当前模型自动起标题（pi 会话名） | `services/tutor_chat.rs`（pi 持久会话，一个对话一个常驻进程 `agent/chat.rs`；用「AI 老师」的任务模型） |
| 对话练习（D92 / D95） | `dialogue_practice.md`（low 思考档；开场一轮 minimal）+ 工作心智 `prompts/skills/dialogue-practice/SKILL.md`（D96 / D99：老师是熟悉这份素材、会教的聊天伙伴，学生主导话题与玩法——换话题、问看法、讨论、玩文字游戏、闲聊都跟着他，也说自己的想法；聊天里顺手教一点（升级学生的话、搭配、用法背景），学生问词义 / 怎么说 / 用错值得学的地方时认真教（讲清、贴近生活的例句、请他用一次，仍一句一句说）；心里定 2–3 个学习目标，小结对照它写；素材是背景不是剧本，练词是顺带的，不插跟读、填空之类的练习环节；纠正分寸、什么时候收尾、按学习者调整；去掉 frontmatter 直接放进系统提示词，`prompts::dialogue_mindset`）+ 开场消息 `messages/dialogue_start.md`（素材的全部资料（`dialogue_material::context_text`，放不下的部分列编号）、优先练的词、以前练过的情况、这个学生以前的情况（`dialogue::learner_history`：最近 8 次对话练习里的纠正、用错 / 别扭的词、记下的新词，去重限条数，D99）、玩法）；这是语音通话：回答短、口语、不用 Markdown、不念标签，先说话、后调用工具，最后一行「中：」写中文字幕，学生的话是语音识别的文字 | `suggest_answers`（英文回答开头，结束这一轮）与练习工具：review_word_use（只收代码匹配到的词）、give_feedback（纠正卡片，原话须出自学生那句）、note_new_word（不在素材词汇里的新词）、finish_practice（小结：用上的词、没用上的优先练的词与句数由代码填，练习标为已结束）、practice_status、read_material / search_material（读、查素材资料）。它们是 sidecar 的本地工具（`agent/src/tools/dialogue.ts`），转调单独的本机练习服务 `mcp__dialogue__*`（`mcp/dialogue_tools.rs`，自己的端口与令牌，pi 里是 codemode、不直接声明给模型）；记录成功且老师这一轮已经说过话时结束这一轮（一轮只说一段话，不会说完记录又补一句）；规则在 `services/dialogue_rules.rs`，结果 `structuredContent.redlark.dialogue` 是更新后的练习记录；不给 `ask_user`，不连 AI 老师的拼读工具 | `services/dialogue.rs`（pi 持久会话，`DialogueHub`；不限轮数，收尾由 AI 按工作心智判断；每句话后附代码算的练习状态；用「对话练习」的任务模型，没设置时沿用 AI 老师对话）；真实模型评测 `services/dialogue_eval.rs`（模拟学生，`--ignored`，记开场第一个字 / 第一句话多久出来、记录后又补话的轮数，`PINDU_EVAL_BOOK_WORDS` 造大词汇本；开放式与教学用例（换话题、问看法、单词接龙、成语接龙、讨论、闲聊、问词义、用错值得学的地方）由评审模型打「跟随」「自然」「教学」分；结果写 `agent/eval/results/dialogue/`） |
| 首页：AI 老师的观察（D89） | `growth_note.md`（low 思考档） | 无（`-nt`，两三句话；`tasks::growth_note_from_reply` 核对数字连同单位都出自事实） | `services/growth_note.rs`（命令 refresh_growth_note；用「AI 老师」的任务模型） |
| 试卷：规划结构（D90） | `exam_plan.md`（medium 思考档）+ `messages/exam_plan.md`（出卷方向的组合：参照的考试、技能、难度、主题、要求、素材、样卷、上一版与修改意见、原型说明） | `submit_exam_plan`（「它的理解」+ 大纲，按原型校验；Rust `exam::validate` 再校验） | `services/exam_generation.rs::plan`（后台任务 exam_plan） |
| 试卷：写材料 | `exam_passage.md` | `submit_exam_passage`（逐句英文 + 中文） | `exam_generation::generate`（存进短文库，同 key 几组共用） |
| 试卷：出一组题 | `exam_items.md`（medium） | `submit_exam_items`（完整参数 + 小题，按原型校验；不合格把问题交回重出一次） | `exam_generation::generate` |
| 试卷：写作与口语评分 | `exam_grade.md` | `submit_exam_grade`（逐维度分 + 评语 + 改进示例） | `services/exam_grading.rs`（口语回答先本机转写，朗读用本机发音评估） |
| 试卷：分析样卷 | `exam_analyze.md` | 素材阅读的只读工具 + `submit_exam_sample` | `services/exam_analysis.rs`（复用 `material_read` 的工作目录） |
| 试卷：照原卷录入（D91） | `exam_transcribe_layout.md`（medium）看版面 / `exam_transcribe_group.md`（low）逐组照抄 / `exam_transcribe_check.md`（medium）逐组对照原卷核对 + 对应 `messages/` | `list_material` / `view_image` / `read_text`（工作目录就是原卷的 pages/）+ `submit_exam_layout` / `submit_exam_group_copy` / `submit_exam_group_check`（全对交 ok；有不对的交改了什么 + 改好的整组，同照抄的校验）（参数要和原型对得上、原型名写错按字段改正 `fixPrototypeNames`、原题号不重复、插图方框合理） | `services/exam_transcription.rs`（Rust 再核对：题数和版面不同要说明、改原型要说明、PDF 文字层对不上的题标待核对、共用文章只存一篇、听力没原文的组标失败；版面信息存 `layout.json` 供重新录入；每组录好后核对一遍，改好的也要通过同样的检查，通不过或核对没做完用原来录的，改了什么写进录入说明） |
| 模型测试 | `fragments/system/model_test.md` | 无（`-nt`） | `services/ai_model.rs::test_model` |

- **AI 生成素材时打标签**（D41）：提词 / 按描述生成单词 / 写短文 / 导入材料翻译的 `submit_*` 工具带可选 `tags`（1–3 个），用户消息列出全部已有标签（`TagService::known_names`，按使用量排序，最多 200 个；视频规划同样），提示词要求先从已有的选、不另起近义或加修饰的变体；Rust 侧 `tag::tags_from_submission` 清理去重。短文入库时同事务加上（`TagService::add_names_conn`）；单词本的标签经前端带到 `start_word_analysis(request.tags)`，只在原本没有单词的（新建的）词汇本保存单词后加上，已有单词的不再追加（失败只记 WARN）。视频片段的标签来自规划。
- 原则：**确定性的工作放进代码或工具**（分词计数、格式校验、日期与复习排期），模型只做判断与生成；结构化结果一律经 `submit_*` 工具交付，Rust 侧再按输入校正（只接受请求中的词、补齐遗漏）。新增 LLM 能力一律做成 agent 任务。
- 任务用哪个模型：命令显式传的 model_id > 「设置 → AI 任务」的任务模型（`app_settings` 表 `agent.model.<task>`，task = extract/phonics/examples/plan/explain/tutor/chat/dialogue/passage/video/exam，chat（AI 老师对话）未设置时沿用 tutor（练习答疑），dialogue（对话练习）未设置时沿用 chat（再沿用 tutor；沿用链逐级找），短文的规划 / 写作 / 出题 / 评分 / 导入翻译都用 passage；视频的整理字幕 / 规划 / 建议 / 切分补全用 video，未设置时沿用 passage；试卷的规划 / 写材料 / 出题 / 评分 / 样卷分析用 exam，未设置时沿用 passage）> 默认模型，统一经 `services/agent_settings.rs::AgentSettingsService::model_for`；批量分析的每批词数 / 同时请求数也在这里（`agent.batch_size` / `agent.max_concurrency`），后端以设置为准；所有 agent 任务共用一个等待上限 `agent.timeout_minutes`（3–60 分钟，默认 15，`agent_settings::task_timeout`）与出错自动重试次数 `agent.max_retries`（0–10，默认 5，启动 pi 时写进它的 settings.json），启动与保存时生效，任务不再各自定。
- 模型配置：`ai_providers.pi_provider`（映射 pi 内置提供商）/ `api`；`ai_models` 的生成参数 `ModelGenerationSettings`（最大输出、温度、思考档、额外参数 → samplingParams、上下文、推理）整体保存；sidecar 启动时由 `agent/src/config.ts` 转成 pi 的 models.json。密钥只经 `REDLARK_KEY_<id>` 环境变量传入。
- 进度：耗时的工作是**后台任务**（`src-tauri/src/jobs.rs`，唯一 owner，不再另建进度管理器）：命令 `start_*` 提交后立即返回 jobId，任务在 agent（同时几个由设置 `agent.job_slots` 决定，默认 2，`Jobs::set_agent_slots`）/ media（同时 1 个）/ transfer（设备互传，同时 2 个）队列里执行，`JobCtx` 报告进度 / 阶段 / detail、检查取消，变化经 `job-updated` 事件推送；前端 `useJobs`（全局 store）/ `useJob(id)`（发起页面的内嵌进度）/ `waitForJob`，任务按 `JobSpec.module`（侧边栏一级页面键）归到模块：词汇本 / 短文库 / 视频库 / 计划右侧显示进行中的数量（呼吸）与没看过的结果，点开是这个模块的任务浮层；侧边栏「设置」上方固定「后台任务」进入任务页 `pages/JobsPage.tsx`（键 `jobs`，进行中与已结束的全部任务）；组件在 `components/Jobs/`。`detached` 任务离开页面继续（批量分析、写短文、导入材料、出题、视频导入 / 规划 / 切分，结果由后端写库；短文内容规划 `passage_plan` 的结果放在 job.result，回到新建短文页接着用），计划学习顺序 `plan_ordering` 也是 detached（重排计划日程）；非 detached 的结果只给页面用，页面离开时取消（素材阅读 `material_read`）。任务只放内存，需要跨重启的状态由业务表自己记。一件事由几个任务完成时用任务组（D76）：组任务 `Lane::Group` 不占队列、汇总子任务（子任务提交后 `Jobs::join_group` 挂上：找组与挂上在同一把锁里，组在同一把锁里确认没有新子任务才结束），界面只列组任务（`types/job.ts::topLevelJobs`），如建计划后的「准备学习计划」（排学习顺序 + 出题 + 起名字，`handlers::join_plan_preparation`）。
- 真实调用回归：`cargo test agent::tasks::tests::real_ -- --ignored`（需 `REDLARK_E2E_MOONSHOT_KEY`）；提示词评测 `node agent/eval/eval-phonics.mjs` / `eval-extract.mjs`（需 `EVAL_MOONSHOT_KEY`，结果写 `agent/eval/results/`）。

## 5. 前端架构（React/TS）

### 5.1 路由
`App.tsx` 的 `switch(currentPage)`，页面通过 `onNavigate(page, params)` 跳转。有效 page 键：
`home` `plans` `plan-detail` `wordbooks` `wordbook-detail` `passages` `create-passage` `import-passage` `passage-detail` `exams`（试卷库，`pages/ExamLibraryPage.tsx`） `create-exam`（新建试卷，`mode`：generate AI 出卷（出卷方向 → AI 规划 → 看它的理解 → 出题，`pages/CreateExamPage.tsx`）/ transcribe 照原卷录入（`pages/create-exam/TranscribeExamForm.tsx`）；试卷库「新建试卷 ▾」两项，同短文库） `exam-detail`（`pages/ExamDetailPage.tsx` + `pages/exam-detail/`：两个页签「试卷」「成绩记录」；「试卷」只有卷面 `ExamPaperTab` / `PaperGroupBlock` 与「显示答案」开关，改部分 / 题组 / 题目在悬停出现的按钮里；改动试卷的入口在页头 ⋯：编辑信息（名称、说明、考试时长）、重新规划（`create-exam` 带 `replanExamId`，和新建同一个流程）、加入已有的题组；录入的试卷有原卷抽屉 `SourceSheet`（录入时的说明也在里面）、待核对的题下一行说明、改题 / 改题组弹窗与框选插图 `FigurePicker`；插图 `exam-practice/ExamFigure`（从原卷页面图裁切，`ExamSourceContext`）） `exam-practice`（模拟考试与成绩报告，整窗，`pages/ExamPracticePage.tsx` + `pages/exam-practice/`：作答是一张卷子从头滚到尾，按试卷的考试时长（`exams.time_limit_sec`，086）倒计时，时间到停止作答、只能交卷；交卷后写作 / 口语评完才出分，成绩用共用的 `PracticeResultCard`（得分 / 满分、正确率、用时）） `word-practice` `today-summary`（今天的学习总结：计划里的练习做完一项直接进下一项，最后一项做完进这里，D80） `word-dictation`（词汇本的线下听写：逐词读三遍、最后看答案，`pages/WordDictationPage.tsx`，纯前端） `dialogue-practice`（对话练习，整窗，D92 第 12 点 / D95：像跟 AI 老师打语音电话，进来就接通（素材的全部内容给老师、优先练的词按学习情况挑、玩法交给老师；老师第一句出声以前显示「正在接通」）；kind + refId 素材，dialogueId 回看那一次的小结（可补总结）；`pages/DialoguePracticePage.tsx` + `pages/dialogue/`：`CallStage`（头像、状态、声波、最近几句字幕）、`useCallMic`（一直听、停顿后交出录音；老师说话时也听，老师照常说（不调小音量），这段识别出来后按 `utils/callSpeech::takeDecision` 判断：老师在说或刚说完 1.5 秒内录到的，只有学生真的开口（三个词以上、不是回声、不像识别幻听的重复，或以 Wait / Sorry 开头；刚说完时另放行 Yes / No / OK 与两三个词的短答，日志里出现过的幻听短句除外，D99）才停下老师发出去；识别前裁掉录音前后的静音（`speechWindow`，`Take.voice` 记下说话的起止），停顿 1.1 秒算说完——回声消除后的残音会被识别成「I am. / I mean.」这类短句，D96；判断记 DEBUG 日志 `UI:dialogue`；老师的状态 `callStatusOf`：「在想」只在等模型时）、`useSpeechQueue`（写完一句读一句）、`useDictationModel`（语音输入模型没下载时引导下载，可改用打字）、挂断后问要不要总结、`SummaryView` 小结；对话内容复用 AI 老师的 `utils/tutorTranscript.ts`，练习自己的整理在 `utils/dialogueTranscript.ts`（去掉练习状态与开场消息、按钮请求、练习工具步骤）与 `utils/callSpeech.ts`（老师回答拆成朗读的英文与「中：」字幕、流式切句、字幕标出用到的目标词）；入口：词汇本、短文 / 场景片段、试卷、学习计划详情页头与视频剪辑编辑器顶栏的「对话练习」（以前的练习在 ⋯「对话练习记录」；共用 `pages/dialogue/useDialogueEntry`，弹窗 `DialogueHistoryDialog`），今天的学习总结里今天学过的素材（`utils/todaySummary.ts::dialogueMaterials`，带 `summary` 参数时退出回到总结）） `passage-practice`（带 `attemptId` 时只读回看那一次，D86） `practice-records`（题组练习记录，首页「学习日历」进入） `badges`（我的徽章，D88） `practice-result` `videos` `video-editor` `tag` `calendar` `tutor` `jobs` `settings`。侧边栏：一级 首页 / 计划 / 日历 / AI 老师（`pages/TutorPage.tsx` + `pages/tutor/`；顶栏右侧快速对话框 `components/QuickAsk` 在任何页面开新对话，⌘K 聚焦，`tutor` 带 prompt 参数），分组「素材库」= 单词本 / 短文库 / 视频库 / 试卷库（`AppShell` 的 `NAV_GROUPS`），分组「标签」= 有素材的标签按数量从多到少（`TagNav`，数量来自 `hooks/useTagUsage`，tagService 改标签后发 `TAGS_CHANGED_EVENT` 自动刷新）→ 标签页 `pages/TagPage.tsx`（按种类分页签，每个页签是对应素材库页面传 `tagId` 的嵌入模式）；列表排序 `components/SortSelect` + `utils/sorting`，分页 `components/ListPagination`；三个素材首页与计划列表共用 `components/MaterialToolbar`（搜索 → 标签筛选与管理 → 专属筛选与排序 → 重置 → 数量）；三个详情页（计划、词汇本、短文）共用页头 `components/DetailHeader`，编辑 / 发送 / 删除在 ⋯ 里；练习类整窗页面共用 `components/PracticeFrame`；弹窗还是页面、弹窗宽度、分步底栏的规则见 `ui-interaction-patterns.md` §3（D83），视频库默认「片段」页签（`pages/videos/`），原始视频是第二页签。剪辑编辑器 `pages/video-editor/`（时间轴自绘，规划操作是 `plan.ts` 纯函数）是整窗页面。路由表唯一 owner 是 `src/navigation.ts` 的 `RouteParams`（键 → 参数类型），`onNavigate` 类型为 `NavigateFn`，无别名键。
设置页（`pages/SettingsPage.tsx` 的 `NAV_GROUPS`）分四组：学习偏好（学习者、朗读与发音、素材与计划、AI 老师——功能怎么表现）；服务与模型（AI 服务、AI 任务、语音服务、本机模型——要先配好的基础依赖）；数据与设备（数据管理、附近的设备）；通用（外观、更新、诊断，放最后）。新设置项按这个口径归组，依赖（服务连接、模型下载）不放进偏好页。
新增页面：`RouteParams`、`TOP_LEVEL_OF`、`PAGE_TITLE` 加键 → pages/ 下建 `XxxPage.tsx` → App.tsx 加 case（tsc 会指出遗漏）。页面由 `AppShell`（侧边栏 + 顶栏面包屑）包裹，只渲染内容区；整窗专注页面（单词拼读、短文练习）列入 `FOCUS_PAGES`。

### 5.2 服务层
```ts
class FooService extends BaseService {
  async getFoo(id: number, setLoading?) {
    return this.executeWithLoading(
      () => this.client.invoke<Foo>('get_foo', { fooId: id }),   // camelCase 参数
      setLoading
    );
  }
}
export const fooService = new FooService();
```
- `ApiResult<T> = { success: true; data: T } | { success: false; error: string; code?; detail? }`（`error` 是给用户看的话，`detail` 是原始错误），调用方必须判 `success`，**不要 try/catch 服务层**；所有服务都返回 ApiResult、不抛异常。
- 现有服务（均为模块级单例，组件内不要 `new`，按文件路径导入）：`wordBookService` · `studyService` · `practiceService` · `calendarService` · `passageService` · `materialService`（资料文件读成文本，单词本提取与短文导入共用）· `dataManagementService` · `ttsService` · `tagService`（标签与单词 ↔ 素材）· `aiModelService` · `agentSettingsService` · `promptProfileService` · `wordExplanationService` · `wordAnalysisService` · `updateService`（应用内更新）· `jobService`（后台任务）· `videoService`（视频库）· `tutorService`（AI 老师独立对话）。
- 类型放 `src/types/*.ts`，字段名与 Rust struct 的序列化结果保持一致（大部分 Rust 类型是 snake_case 输出；`types/tts.rs` 等少数标了 `rename_all = "camelCase"`，改字段前先看 Rust 侧的 serde 属性）。

### 5.3 样式与主题
标准：**shadcn/ui + Tailwind CSS v4**。原语在 `src/components/ui/`，业务组件组合原语，类名用 `cn()` 合并，导入用 `@/` 别名；颜色只用语义 token 类（`bg-primary`、`text-muted-foreground`），禁止硬编码色值与 Tailwind 原始色板；交互统一用 Button / Dialog / AlertDialog / sonner toast / Form / DropdownMenu，图标 `lucide-react`。细则、接入验收与迁移共存规则以 `.claude/skills/deliver-frontend-react/references/ui-system-standard.md` 为准。
- **交互与布局不自己发明**：先按场景采用 shadcn Blocks / Examples / 组件文档示例，其次 WAI-ARIA 与桌面平台惯例；都没有才自定义并在批次说明中写明理由。场景 → 模式表见 `.claude/skills/deliver-frontend-react/references/ui-interaction-patterns.md`；它的 §5 是桌面应用约定（本项目是桌面 app，不按网页做）。
- **改版不丢功能**：每个改版 / 重做批次先从代码盘点该页功能清单，完成后逐条核对；删减或合并功能须用户同意。
- 新增原语用 `npx shadcn@latest add <name>`（生成后检查导入应为 `@/lib/utils`、未安装名为 `cn` 的包、未往 app.css 追加 `.dark {}`）。
- 只写 Tailwind 类，不新建 `.module.css` 或全局 CSS 变量；全局样式只在 `styles/app.css`。轻提示用 `useToast()`（底层 sonner，右下角），页面加载失败用 `PageError`、弹窗 / 表单内提交失败用 `InlineError`，设置类页面用 `components/SettingsLayout`；何时用哪种、标题与原因怎么写（“已…” / “无法…” + `result.error`）见 `ui-interaction-patterns.md` §6。服务层失败的 `result.error` 已由 `api/errors.ts::toUserMessage` 转成用户能看懂的说法，调用点不再拼兜底文案。
- 正式版有内容安全策略（`tauri.conf.json` `app.security.csp`，开发版不套用）：轻提示、对话框滚动锁定等会在运行时插入 `<style>`，所以 `style-src` 允许 `'unsafe-inline'` 并且 `dangerousDisableAssetCspModification` 含 `style-src`（否则 Tauri 加 nonce 后 `'unsafe-inline'` 失效、提示看不见；`check-release-invariants.py` 强制）。新增要加载外部资源或插入样式 / 脚本的库时，打正式包验证一次。
- 主题 owner：`useTheme`（全局单一状态，偏好 浅色 / 深色 / 跟随系统存 localStorage）写 `document.documentElement[data-theme]`，`dark:` 经 `@custom-variant` 跟随 `data-theme`。最小窗口 1200×800，窄屏断点 `max-md:` / `max-sm:`。

## 6. AI 提示词
提示词全部是 `src-tauri/src/prompts/` 下的独立文件，`include_str!` 编译进二进制，由 `src-tauri/src/prompts.rs`（唯一 owner）选片段、填变量、渲染：
- `agent/*.md`：各任务系统提示词模板 —— `extract_words.md`（提词）· `generate_words.md`（按意图生成）· `phonics_batch.md`（批量拼读 + 规则库）· `study_plan_order.md`（学习顺序）· `word_explain.md`（单词讲解，正规记忆法 + 正确性自查）· `word_examples.md`（例句）· `word_tutor.md`（AI 老师答疑）· `passage_plan.md` / `passage_generate.md` / `passage_questions.md` / `passage_grade.md` / `passage_translate.md`（短文：内容规划 / 写短文 / 出题 / 开放题评分 / 导入材料翻译）· `video_plan.md` / `video_plan_suggest.md`（视频：规划场景切分 / 切分要求建议）· `sentence_analyze.md`（句子分析）· `tutor_chat.md`（AI 老师独立对话）· `growth_note.md`（首页 AI 老师的观察）。规则、格式、正确性约束写死在模板里；学习者、水平、语言、风格、补充要求经 `{{变量}}` 注入。
- `fragments/<维度>/<取值>.md`：learner / level / language / explain_length / memory / tutor_style / phonics_terms / ipa / extract_mode / system（模型测试）。
- `messages/*.md`：发给模型的用户消息模板（单词资料、答疑上下文、例句任务等）。
- 语法：`{{x}}` 替换，**变量为空的整行删除**；`{{#x}}…{{/x}}` 非空才保留、`{{^x}}…{{/x}}` 为空才保留。新增变量必须在 `prompts::tests` 里保证所有任务 × 预设渲染后无残留 `{{`。
- 学习者档案 `PromptProfile`（`app_settings` 键 `prompt.profile`，`services/prompt_profile.rs`；界面分在「设置 → 学习者」、「设置 → AI 老师」的人设（名字、说话风格、怎么称呼学习者、人设描述、小问题）与「设置 → AI 任务」的补充要求）：预设 小学生（默认，等同模板化前的行为）/ 中学生 / 成人，套用预设不改 AI 老师的人设。AI 老师对话的改动权限（`agent.tutor.permission`：删除前问 / 改动都问 / 只查看，sidecar 确认门按工具注解执行）与推荐下一步开关在 AgentSettings 里；改这些设置后空闲的对话进程重启以生效。
- 单词本场景（D22）：单词本的标题 + 描述 + 主题标签经 `messages/book_scene.md` 渲染（`prompts::book_scene`，读取在 `PromptProfileService::book_scene`），放在生成、提取、拼读分析、例句、讲解、答疑的**用户消息**最前面（不进系统提示词）；生成 / 提取时定好的释义经 `start_word_analysis(meanings)` → `PhonicsContext` 传给拼读分析沿用。
- **改提示词需要重新编译**；工具（参数 schema、校验）在 `agent/src/tools/*.ts`，改工具需 `npm run agent:build`。
- 改提示词前后用 `agent/eval/` 评测对比：先 `cd src-tauri && cargo test prompts::tests::render_eval_prompts -- --ignored` 渲染到 `agent/eval/rendered/<预设>/`（不入库），`EVAL_PRESET=primary|secondary|adult` 选预设；结论写进 work item evidence。

## 7. 开发规范（硬性）

### 7.1 数据库迁移
1. **只增不改**：任何表结构变更都新建 `NNN_description.sql`，序号连续（下一号 090），绝不修改已有迁移。
2. **禁止删库重建**解决问题；向前兼容现有数据（SQLite 改列需走 建新表 → 拷数据 → drop → rename 模式，参考 020/023/031）。
3. 新增迁移后在 Repository 里补对应字段映射，并同步 `types/*.rs` 与 `src/types/*.ts`。
4. 怎样在 SQLite + sqlx 上做到以上三条（重建表模式、兼容已有数据、空库/真实库双验证）以 `.claude/skills/deliver-backend-rust/references/sqlx-migration-standards.md` 为准。`.claude/hooks/guard-migrations.sh` 会拦截对已有迁移文件的编辑。
5. **升级安全（发行不变量）**：0.1.0 是第一个发行版，之后用户从 GitHub Releases 下载或经应用内更新覆盖安装升级。`tauri.conf.json` 的 identifier、`app_paths::DB_FILE` 永不修改；已提交到 main 的迁移登记在 `src-tauri/migrations.lock`（sha256），新迁移提交前用 `python3 scripts/check-release-invariants.py --update` 登记，已登记的不可修改 / 删除 / 改名（verify 与 CI 强制）。迁移须能在“上一个发行版的真实数据”上执行成功，`startup::tests` 有端到端升级用例。

### 7.2 Tauri 命令与参数
- Rust 参数 `snake_case`，前端 invoke 传 `camelCase`，Tauri 自动转换（`bookId` ↔ `book_id`）。前端**禁止**传下划线键名。
- 命令参数用基础类型：`String / Option<String> / i64 / Option<i64> / bool / Vec<String>`；避免 `Option<Id>` 别名和自定义枚举作为顶层参数（复杂数据用一个 `request: XxxRequest` 结构体）。
- 签名模板：`pub async fn cmd(app: AppHandle, ...) -> AppResult<T>`。
- 完整映射表见 `docs/NAMING_CONVENTIONS.md`；serde 形状、类型同步与六点对账清单以 `.claude/skills/deliver-contract-and-data/references/tauri-ipc-contract.md` 为准。

### 7.3 代码风格
- TS：函数组件 + Hooks；named export（`App.tsx`/部分 pages 仍是 default export，新代码不要再加）；业务组件 PascalCase、一目录一组件（`src/components/ui/` 的 shadcn 原语例外，kebab-case 单文件）；样式只写 Tailwind；接口字段补 JSDoc。
- Rust：`cargo fmt`；`cargo check` / `cargo clippy` 零警告（verify 用 `-D warnings` 强制）；SQL 只在 repositories；错误用 `AppError` 变体而不是 `anyhow!` 字符串直接上抛。
- 一个用户动作写多张表 → service 开事务、repository 写方法接收 `&mut SqliteConnection`（`.claude/skills/deliver-backend-rust/references/transaction-and-repository-conventions.md`）。不留 `TODO` 空实现，不吞 contract 写入的错误。
- 错误 wire 形状固定为 `{code, message}`（`AppError` 手写 Serialize），见 IPC contract §4。
- 日志：handler 入口 `api_request`，出口 `api_response`（只读查询 `get_/list_/preview_/find_/diagnose_` 成功记 DEBUG，其余 INFO，失败一律 ERROR）；日志参数里不得出现 API Key 明文，长文本只记长度。前端禁止 `console.log/info/debug`（ESLint `no-console` + 棘轮）。
  - 级别含义：ERROR = 操作失败、需要排查；WARN = 降级 / 自动恢复 / 结果可疑但继续（重试、校验退回、读设置失败用默认）；INFO = 用户动作与业务结果（改数据的命令、练习完成摘要、后台任务提交 / 结束、AI 运行开始 / 完成、启动与升级）；DEBUG = 排查明细（只读查询、SQL、发给模型的消息与工具结果）。
  - 组件名大写（`API` `AGENT` `JOB` `DATABASE` `STARTUP` `TTS` …）；前端经 `apiClient.log` → `write_client_log` 写入，组件名带 `UI:` 前缀（界面崩溃、未捕获异常、没进到命令里的 IPC 错误）。不要留 `*_DEBUG` 之类的临时组件；吞掉的错误（`.ok()`、`let _ =`）若影响结果，至少记一条 WARN。完整规范与改动自查清单：`docs/LOGGING.md`（新增功能时按它判断要不要记、记几级）。
- 敏感数据：API Key 不得出现在任何返回给前端的列表类型里（用 `*Safe` 类型 + `mask_api_key`）。

### 7.4 测试与验证
- 算法/统计/状态机/多表写入用例写 Rust 测试（crate 内，`test_support::memory_pool()`）；前端纯函数写 `*.test.ts`。
- 没有 Rust 工具链的环境（如受限网络的 agent 环境）不得声称编译/测试通过；在检查点请开发者运行 `npm run verify` 并读取日志。
- UI 流程需 `npm run tauri:dev` 手工验证；提交前至少跑 `npm run type-check && cargo check`。
- 改动命令签名时，全局 grep 前端 `invoke<...>('command_name'` 确认调用点同步。

### 7.5 时间与时区
用户决定：**存储一律 UTC，展示按客户端（本机）时区**。完整规范：`.claude/skills/deliver-contract-and-data/references/time-and-timezone.md`。
- 两类值：**时刻**（`*_at` / `*_time`）存 UTC 定长 `YYYY-MM-DDTHH:MM:SS.sssZ`；**日历日期**（`*_date`）存 `YYYY-MM-DD`，永不做时区换算。历史上的 `YYYY-MM-DD HH:MM:SS` 与 `to_rfc3339()` 值已由迁移 047 归一；读取仍一律经解析函数。
- “今天”按本机本地日期：后端只经 `time::local_today()`（一次请求取一次），前端 `useToday()` / `localToday()`；禁止截取 UTC 字符串当日期、禁止 `new Date('YYYY-MM-DD')`。
- 前端解析与展示只经 `src/utils/datetime.ts`（ESLint 强制）；后端取时只经 `src-tauri/src/time.rs`（`scripts/check-time.py` 棘轮，基线 `.time-baseline.json`），写入时刻显式绑定（INSERT 列出全部时刻列，不依赖旧格式的列 DEFAULT）；写入路径的测试末尾调用 `time::assert_instants_canonical`。

### 7.6 面向用户的内容

写文档前明确主要读者与目标任务；产品用户、开发维护人员、产品与宣传制作人员、编码助手的内容按各自用途分开，正文、导航、相关链接与附录均不得混用。文档受众与入口的具体边界见下方规约。

用户是学英语的普通人，不是计算机从业者。界面文案、提示与报错、更新说明（`docs/releases/`，同时显示在应用「更新内容」里）、用户文档（README 全文、INSTALL.md、SECURITY.md）只写用户能感知的变化和要做的事。README 不设开发章节或内部资料索引；实现与开发管理内容及其入口归开发者或内部产品文档。操作所需的路径、服务配置和准确隐私披露按规约中的例外处理。规约 owner：`.claude/skills/sdd-work/references/user-facing-writing.md`（界面细则另见 `ui-interaction-patterns.md` §6–7）。

## 8. 已知债务 / 注意事项


- 历史迁移 020 / 021 / 023 / 031 在外键开启下重建 `study_plans`，会级联清空当时已有计划的子表数据（已实测）；不要以它们为重建模板，见 `sqlx-migration-standards.md`。
- `src/types/api.ts` 中 Health/Export/Import 类型对应的后端未实现。
- `src-tauri/Cargo.toml` 的 `[lib] name = "redlark_app_lib"`，包名 `pindu-app`；应用数据目录随 identifier 为 `com.redlark.pindu-app`（macOS: `~/Library/Application Support/com.redlark.pindu-app/`）。**identifier 与库文件名发布后永不修改**（见 §7.1 第 5 条）；productName 可以改（只影响应用名，macOS 上旧名字的 .app 需要用户手动删除）。
- `CLAUDE.md` + `.claude/skills` 是唯一的 agent 规则入口，不再引入其它工具（Augment、spec-workflow、superpowers 等）的规则文件。
- 前端自动化测试刚起步（`node --test` 覆盖纯函数）；组件行为仍靠 `tauri:dev` 走查。

## 9. 典型改动路径

**加一个新后端命令并在前端使用**
1. `repositories/xxx_repository.rs` 加查询方法 → 2. `services/xxx.rs` 加业务方法 → 3. `handlers/xxx.rs` 加 `#[tauri::command]` → 4. `lib.rs` `generate_handler!` 注册 → 5. `src/types/*.ts` 补类型 → 6. `src/services/xxxService.ts` 加方法 → 7. 页面/组件调用并处理 `success === false`。

**改表结构**
`migrations/090_*.sql` → Repository 映射 → `types/*.rs` → `src/types/*.ts` → 受影响的 Service/组件。

**改 AI 行为**
`src-tauri/src/prompts/agent/*.md`（提示词）/ `agent/src/tools/*.ts`（工具与校验）→ `agent::tasks` 的结果校正 → `npm run agent:build` + 重新编译 → `agent/eval/` 前后对比 + 设置页「测试」与真实 Provider 验证 → 在 DECISIONS.md 追加决策。

## 10. 仓库 Skills（开发与产品传播）

多步骤工作由 `.claude/skills/<id>/SKILL.md` 定义流程，本文件只保留共通事实与硬约束。完整导航见 `.claude/skills/README.md`。

**开始任何任务前**：读本文件 → `git status --short` 保护他人未提交改动 → 如有匹配的 `.claude/work/<work-id>/` 先读 `progress.md` → 按 Skill 的 description 选最小匹配入口并完整读取其 `SKILL.md`。

| 场景 | 入口 |
| --- | --- |
| 产品宣传海报方案、文案、版式、生成与修改 | `promo-poster-design`（共同规约：`docs/promo/README.md`） |
| 海报审图、文字与排版检查 | `promo-poster-review` |
| 产品宣传片策划、剧本与分镜 | `promo-video-script`（剧本管理：`docs/videos/README.md`） |
| 按剧本生成宣传片、换封面或修改画面 | `promo-video-produce` |
| 宣传片审片、清晰度与元素定位检查 | `promo-video-review` |
| 端到端 feature / bugfix / refactor / improvement | `sdd-work`（再分流到 plan / analyze / implement / verify） |
| 软件开发方案、拆批次 | `sdd-plan` |
| 原因不清、数据不对、命令调用失败 | `sdd-analyze`（证据地图：`sdd-analyze/references/redlark-diagnostic-map.md`） |
| 执行一个已明确的批次 | `sdd-implement` → 调度 `deliver-backend-rust` / `deliver-frontend-react` / `deliver-contract-and-data` / `deliver-ai-prompt` |
| 软件功能验收、测一下 | `sdd-verify`（方法：`sdd-verify/references/verification-methods.md`） |
| 续跑、交接 | `harness-context-memory` |
| 把失败补成测试 | `harness-regression-curation` |
| 改本文件 / Skill / hook | `harness-governance` |
| 发布新版本（仅显式） | `/sdd-release`（人看的流程：`docs/RELEASING.md`） |
| 已发布版本的小缺陷快速修复并发修订版（仅显式） | `/sdd-hotfix`（有准入条件：无迁移、不碰更新与构建链路、不升级依赖、不加功能；不满足改走 `/sdd-release`） |

**从改动到发布**：每个改动在 `sdd-work` 判断发布影响；验收通过后，用户可见的改动记入 `docs/releases/UNRELEASED.md`；提交到 main 且 CI 绿才算完成；发版由用户显式 `/sdd-release`（UNRELEASED.md → `vX.Y.Z.md` → 打标签 → CI 出 Release 草稿 → 用户发布 → 应用内更新）。

**原则**：任务类型只改变要保护的约束，不选择不同的阶段链；当前会话能闭环的任务不建 work item；`progress.md` 是运行状态唯一 owner；没有实际命令或可复查产物不得声称验证通过；`cargo check` 通过不证明命令已注册，`tsc` 通过不证明字段对得上（字段对账用 `check-type-sync.py`）。

**可执行 gate**（`.claude/settings.json`）：编辑已有迁移文件、`sed -i`/`git checkout` 历史迁移、删除应用数据库、整文件输出 `.env`/密钥会被 hook 拦截并提示替代做法。
