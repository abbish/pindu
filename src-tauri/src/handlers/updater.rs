//! 应用内更新（tauri-plugin-updater）：检查 → 下载并安装（进度经 Channel 推送）→ 重启。
//!
//! 更新源（tauri.conf.json `plugins.updater.endpoints`）依次是阿里云 OSS 香港的镜像与 GitHub Releases：
//! 国内连 GitHub 经常很慢或连不上，镜像由 `.github/workflows/mirror.yml` 在 Release 发布后同步（`scripts/mirror-release.mjs`），
//! 镜像上的 `latest.json` 指向镜像里的更新包；从镜像下载失败时改从 GitHub 下同名文件。
//! 下载的安装包用内置公钥验签，签名不对就拒绝安装，所以镜像只要求可用、不要求可信。
//! 日志（组件 UPDATE）：检查时每个地址一行（结果、原因、用时）与结论；下载记来源、大小、用时、平均速度，慢时每 30 秒记一次进度。
//! 开发版测试：`PINDU_UPDATE_ENDPOINT` 换更新地址（几个用逗号隔开），`PINDU_UPDATE_NO_INSTALL` 下载并验签后不安装。
//! 有 AI 任务（agent sidecar）在运行时不安装；开始安装后不再启动新的 sidecar（见 `agent::session`）。

use crate::agent::session::{begin_update_install, cancel_update_install};
use crate::error::{AppError, AppResult};
use crate::handlers::finish;
use crate::logger::Logger;
use crate::net_error::describe;
use crate::types::common::{UpdateInfo, UpdateProgress};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, Url};
use tauri_plugin_updater::{Update, Updater, UpdaterExt};

/// 最近一次检查到、等待安装的更新（安装失败时保留，便于重试）
#[derive(Default)]
pub struct PendingUpdate(pub Mutex<Option<Update>>);

/// 前端据此把错误说成“更新服务器”的问题（而不是 AI 服务），见 `src/api/errors.ts`
const CHECK_FAILED: &str = "检查更新失败";
const INSTALL_FAILED: &str = "安装更新失败";

/// 镜像上更新包的地址前缀（`<前缀>v<版本>/<文件名>`），与 GitHub 的下载地址一一对应
const MIRROR_BASE: &str = "https://pindu-update-center.oss-cn-hongkong.aliyuncs.com/";
const GITHUB_DOWNLOAD_BASE: &str = "https://github.com/abbish/pindu/releases/download/";
/// 每个更新地址读 latest.json 的总时长上限：连不上时尽快换下一个地址、给出结果，不让界面一直「检查中」
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);
/// 建立连接的上限（检查与下载都用）
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// 下载时多久收不到数据算断（只限停顿，不限总时长：网慢时大文件照样能下完）
const READ_TIMEOUT: Duration = Duration::from_secs(30);
/// 下载时每隔多久记一行进度（快的下载记不到）
const PROGRESS_LOG_EVERY: Duration = Duration::from_secs(30);

fn invalid(e: impl std::fmt::Display) -> AppError {
    AppError::ValidationError(format!("更新地址无效：{e}"))
}

/// 更新地址：tauri.conf.json `plugins.updater.endpoints`；开发版可用环境变量换掉（几个用逗号隔开）
fn endpoints(app: &AppHandle) -> AppResult<Vec<Url>> {
    #[cfg(debug_assertions)]
    if let Some(urls) = std::env::var("PINDU_UPDATE_ENDPOINT")
        .ok()
        .filter(|v| !v.is_empty())
    {
        return urls
            .split(',')
            .map(|u| u.trim().parse().map_err(invalid))
            .collect();
    }
    app.config()
        .plugins
        .0
        .get("updater")
        .and_then(|u| u.get("endpoints"))
        .and_then(|e| e.as_array())
        .map(|list| {
            list.iter()
                .filter_map(|v| v.as_str())
                .map(|u| u.parse().map_err(invalid))
                .collect()
        })
        .unwrap_or_else(|| Err(AppError::InternalError("没有配置更新地址".to_string())))
}

/// 只读一个地址的更新器（逐个地址试，好记下每个地址的结果）
fn updater_for(app: &AppHandle, url: Url) -> AppResult<Updater> {
    app.updater_builder()
        .endpoints(vec![url])
        .map_err(invalid)?
        .timeout(CHECK_TIMEOUT)
        .configure_client(|client| {
            client
                .connect_timeout(CONNECT_TIMEOUT)
                .read_timeout(READ_TIMEOUT)
        })
        .build()
        .map_err(|e| AppError::InternalError(format!("无法初始化更新：{e}")))
}

/// 日志里地址的叫法：镜像 / GitHub / 主机名
fn source_label(url: &str) -> String {
    if url.starts_with(MIRROR_BASE) {
        "镜像".to_string()
    } else if url.contains("github.com") || url.contains("githubusercontent.com") {
        "GitHub".to_string()
    } else {
        url.parse::<Url>()
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_else(|| url.to_string())
    }
}

/// 镜像上的更新包在 GitHub 上的同名地址；不是镜像地址时返回 None
fn github_fallback(url: &str) -> Option<String> {
    url.strip_prefix(MIRROR_BASE)
        .filter(|rest| !rest.is_empty())
        .map(|rest| format!("{GITHUB_DOWNLOAD_BASE}{rest}"))
}

/// 一个地址读不到更新信息的原因。插件对非 200 的响应只报「没找到有效的更新信息」、不带状态码，
/// 这时再请求一次拿到状态码（只在失败时多这一次）
async fn check_failure(e: &tauri_plugin_updater::Error, url: &Url) -> String {
    match e {
        tauri_plugin_updater::Error::Reqwest(r) => describe(r),
        tauri_plugin_updater::Error::ReleaseNotFound => {
            let client = match reqwest::Client::builder()
                .timeout(Duration::from_secs(5))
                .build()
            {
                Ok(client) => client,
                Err(err) => return format!("没找到有效的更新信息（{err}）"),
            };
            match client.get(url.clone()).send().await {
                Ok(res) if !res.status().is_success() => {
                    format!("HTTP {}：服务器上没有有效的更新信息", res.status().as_u16())
                }
                Ok(_) => "更新信息的内容不对（不是有效的 latest.json）".to_string(),
                Err(err) => describe(&err),
            }
        }
        other => describe(other),
    }
}

/// 能否在应用内安装：Linux 只有 AppImage 支持，deb / rpm 装的只提示去下载
fn can_install() -> bool {
    !cfg!(target_os = "linux") || std::env::var_os("APPIMAGE").is_some()
}

fn mb(bytes: u64) -> f64 {
    bytes as f64 / 1_000_000.0
}

/// 检查更新：有新版本返回版本信息（并记下，供 install_update 使用），已是最新返回 None。
/// 按顺序试每个更新地址，每个地址的结果记一行，最后记结论。
/// `trigger`：auto 自动检查 / manual 用户点的（只用于日志）
#[tauri::command]
pub async fn check_for_update(
    app: AppHandle,
    trigger: Option<String>,
) -> AppResult<Option<UpdateInfo>> {
    let logger = app.state::<Logger>().inner().clone();
    let trigger = trigger.unwrap_or_else(|| "auto".to_string());
    logger.api_request("check_for_update", Some(&format!("trigger: {trigger}")));
    let result = async {
        let current = app.package_info().version.to_string();
        let urls = endpoints(&app)?;
        let mut failures = Vec::new();
        for (i, url) in urls.iter().enumerate() {
            let label = source_label(url.as_str());
            let started = Instant::now();
            match updater_for(&app, url.clone())?.check().await {
                Ok(update) => {
                    let seconds = started.elapsed().as_secs_f64();
                    let conclusion = match &update {
                        Some(u) => format!("发现新版本 {}（当前 {current}）", u.version),
                        None => format!("已是最新（{current}）"),
                    };
                    logger.info(
                        "UPDATE",
                        &format!(
                            "检查更新（{trigger}）：{conclusion}，来自{label}，用时 {seconds:.1}s"
                        ),
                    );
                    let info = update.as_ref().map(|u| UpdateInfo {
                        version: u.version.clone(),
                        current_version: u.current_version.clone(),
                        notes: u.body.clone(),
                        can_install: can_install(),
                    });
                    *app.state::<PendingUpdate>().0.lock().unwrap() = update;
                    return Ok(info);
                }
                Err(e) => {
                    let seconds = started.elapsed().as_secs_f64();
                    let reason = check_failure(&e, url).await;
                    let next = if i + 1 < urls.len() {
                        "换下一个地址"
                    } else {
                        "没有别的地址了"
                    };
                    logger.warn(
                        "UPDATE",
                        &format!(
                            "检查更新（{trigger}）：{label}读不到更新信息，用时 {seconds:.1}s，{next}"
                        ),
                        Some(&format!("{url}：{reason}")),
                    );
                    failures.push(format!("{label}：{reason}"));
                }
            }
        }
        Err(AppError::ExternalServiceError(format!(
            "{CHECK_FAILED}：{}",
            failures.join("；")
        )))
    }
    .await;
    finish(&logger, "check_for_update", result)
}

/// 下载进度：推给界面（按百分比节流），每 30 秒记一行日志（下载慢时看得出进度与速度）
struct Meter<'a> {
    channel: &'a Channel<UpdateProgress>,
    logger: &'a Logger,
    label: &'a str,
    downloaded: u64,
    total: Option<u64>,
    last_percent: Option<u64>,
    started: Instant,
    last_log: Instant,
}

impl<'a> Meter<'a> {
    fn new(channel: &'a Channel<UpdateProgress>, logger: &'a Logger, label: &'a str) -> Self {
        let now = Instant::now();
        Self {
            channel,
            logger,
            label,
            downloaded: 0,
            total: None,
            last_percent: None,
            started: now,
            last_log: now,
        }
    }

    fn on_chunk(&mut self, chunk: usize, total: Option<u64>) {
        self.downloaded += chunk as u64;
        self.total = total;
        let percent = total.map(|t| self.downloaded * 100 / t.max(1));
        if percent.is_none() || percent != self.last_percent {
            self.last_percent = percent;
            let _ = self.channel.send(UpdateProgress {
                downloaded: self.downloaded,
                total,
            });
        }
        if self.last_log.elapsed() >= PROGRESS_LOG_EVERY {
            self.last_log = Instant::now();
            self.logger.info(
                "UPDATE",
                &format!("下载中（{}）：{}", self.label, self.summary()),
            );
        }
    }

    /// 「已下载 12.3 / 68.0 MB（18%），用时 40s，平均 0.31 MB/s」
    fn summary(&self) -> String {
        let seconds = self.started.elapsed().as_secs_f64();
        let size = match self.total {
            Some(t) => format!(
                "{:.1} / {:.1} MB（{}%）",
                mb(self.downloaded),
                mb(t),
                self.downloaded * 100 / t.max(1)
            ),
            None => format!("{:.1} MB", mb(self.downloaded)),
        };
        format!(
            "已下载 {size}，用时 {seconds:.0}s，平均 {:.2} MB/s",
            mb(self.downloaded) / seconds.max(0.001)
        )
    }
}

/// 下载一次（含验签），记下开始、结果、大小、用时与速度
async fn download_logged(
    update: &Update,
    channel: &Channel<UpdateProgress>,
    logger: &Logger,
) -> Result<Vec<u8>, tauri_plugin_updater::Error> {
    let url = update.download_url.to_string();
    let label = source_label(&url);
    logger.info(
        "UPDATE",
        &format!("开始下载 {}（{label}）：{url}", update.version),
    );
    let mut meter = Meter::new(channel, logger, &label);
    let result = update.download(|c, t| meter.on_chunk(c, t), || {}).await;
    match &result {
        Ok(_) => logger.info(
            "UPDATE",
            &format!("下载完成并通过验签（{label}）：{}", meter.summary()),
        ),
        Err(e) => logger.warn(
            "UPDATE",
            &format!("下载失败（{label}）：{}", meter.summary()),
            Some(&format!("{url}：{}", describe(e))),
        ),
    }
    result
}

/// 下载并安装检查到的更新；进度（已下载字节 / 总字节）经 `on_progress` 推送。
/// Windows 上安装器会接管并关闭应用；其它系统安装完成后由前端调用 restart_app。
#[tauri::command]
pub async fn install_update(app: AppHandle, on_progress: Channel<UpdateProgress>) -> AppResult<()> {
    let logger = app.state::<Logger>().inner().clone();
    logger.api_request("install_update", None);
    // 克隆而不是取走：安装失败时还能直接重试
    let pending = app.state::<PendingUpdate>().0.lock().unwrap().clone();
    let result = async {
        let update = pending.ok_or_else(|| {
            AppError::ValidationError("没有待安装的更新，请先检查更新".to_string())
        })?;
        if !can_install() {
            return Err(AppError::ValidationError(
                "这种安装方式不支持应用内更新，请下载新的安装包".to_string(),
            ));
        }
        let active = app.state::<crate::jobs::Jobs>().active_titles();
        if !active.is_empty() {
            return Err(AppError::ValidationError(format!(
                "「{}」等 {} 个后台任务正在进行，等它们完成后再更新",
                active[0],
                active.len()
            )));
        }
        // AI 老师与对话练习闲置的进程先关掉（再打开时 pi 从会话文件恢复）
        app.state::<crate::agent::chat::ChatHub>()
            .close_idle(std::time::Duration::ZERO)
            .await;
        app.state::<crate::services::dialogue::DialogueHub>()
            .close_idle(std::time::Duration::ZERO)
            .await;
        if let Err(n) = begin_update_install() {
            return Err(AppError::ValidationError(format!(
                "有 {n} 项任务正在进行，等它们完成后再更新"
            )));
        }
        let mut source = update.clone();
        let mut downloaded = download_logged(&source, &on_progress, &logger).await;
        if downloaded.is_err() {
            if let Some(url) =
                github_fallback(source.download_url.as_str()).and_then(|u| u.parse().ok())
            {
                logger.info("UPDATE", "镜像下载失败，改从 GitHub 下载");
                source.download_url = url;
                downloaded = download_logged(&source, &on_progress, &logger).await;
            }
        }
        // 开发版测试用：下载并验签后停下，不真的安装（Windows 上安装会装上正式版并关掉应用）
        #[cfg(debug_assertions)]
        if std::env::var_os("PINDU_UPDATE_NO_INSTALL").is_some() {
            if let Ok(bytes) = &downloaded {
                cancel_update_install();
                logger.info(
                    "UPDATE",
                    &format!(
                        "开发版测试：已从 {} 下载 {} 字节并通过验签，没有安装",
                        source.download_url,
                        bytes.len()
                    ),
                );
                return Err(AppError::ValidationError(
                    "开发版测试：已下载并通过验签，没有安装".to_string(),
                ));
            }
        }
        let installed = match downloaded {
            Ok(bytes) => {
                logger.info("UPDATE", &format!("开始安装 {}", update.version));
                source.install(bytes)
            }
            Err(e) => Err(e),
        }
        .map_err(|e| AppError::ExternalServiceError(format!("{INSTALL_FAILED}：{}", describe(&e))));
        match installed {
            Ok(()) => {
                *app.state::<PendingUpdate>().0.lock().unwrap() = None;
                logger.info(
                    "UPDATE",
                    &format!("Installed {}（等待重启）", update.version),
                );
                Ok(())
            }
            Err(e) => {
                cancel_update_install();
                Err(e)
            }
        }
    }
    .await;
    finish(&logger, "install_update", result)
}

/// 重启应用（安装更新后）
#[tauri::command]
pub async fn restart_app(app: AppHandle) -> AppResult<()> {
    app.state::<Logger>()
        .info("UPDATE", "Restarting to finish update");
    app.restart()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirror_url_maps_to_same_file_on_github() {
        assert_eq!(
            github_fallback(
                "https://pindu-update-center.oss-cn-hongkong.aliyuncs.com/v0.7.3/Pindu_0.7.3_x64-setup.exe"
            )
            .as_deref(),
            Some("https://github.com/abbish/pindu/releases/download/v0.7.3/Pindu_0.7.3_x64-setup.exe")
        );
        assert_eq!(
            github_fallback("https://github.com/abbish/pindu/releases/download/v0.7.3/a.exe"),
            None
        );
        assert_eq!(github_fallback(MIRROR_BASE), None);
    }

    #[test]
    fn source_labels() {
        assert_eq!(source_label(&format!("{MIRROR_BASE}latest.json")), "镜像");
        assert_eq!(
            source_label("https://github.com/abbish/pindu/releases/latest/download/latest.json"),
            "GitHub"
        );
        assert_eq!(
            source_label("http://127.0.0.1:8787/a/latest.json"),
            "127.0.0.1"
        );
    }
}
