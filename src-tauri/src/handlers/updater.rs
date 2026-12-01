//! 应用内更新（tauri-plugin-updater）：检查 → 下载并安装（进度经 Channel 推送）→ 重启。
//!
//! 更新源（tauri.conf.json `plugins.updater.endpoints`）依次是阿里云 OSS 香港的镜像与 GitHub Releases：
//! 国内连 GitHub 经常很慢或连不上，镜像由 `.github/workflows/mirror.yml` 在 Release 发布后同步（`scripts/mirror-release.mjs`），
//! 镜像上的 `latest.json` 指向镜像里的更新包；从镜像下载失败时改从 GitHub 下同名文件。
//! 下载的安装包用内置公钥验签，签名不对就拒绝安装，所以镜像只要求可用、不要求可信。
//! 开发版测试：`PINDU_UPDATE_ENDPOINT` 换更新地址（几个用逗号隔开），`PINDU_UPDATE_NO_INSTALL` 下载并验签后不安装。
//! 有 AI 任务（agent sidecar）在运行时不安装；开始安装后不再启动新的 sidecar（见 `agent::session`）。

use crate::agent::session::{begin_update_install, cancel_update_install};
use crate::error::{AppError, AppResult};
use crate::handlers::finish;
use crate::logger::Logger;
use crate::types::common::{UpdateInfo, UpdateProgress};
use std::sync::Mutex;
use std::time::Duration;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};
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

fn updater(app: &AppHandle) -> AppResult<Updater> {
    #[allow(unused_mut)]
    let mut builder = app.updater_builder();
    #[cfg(debug_assertions)]
    if let Some(urls) = std::env::var("PINDU_UPDATE_ENDPOINT")
        .ok()
        .filter(|v| !v.is_empty())
    {
        // 可以写几个，用逗号隔开，按顺序试（同正式的镜像 → GitHub）
        let urls = urls
            .split(',')
            .map(|u| u.trim().parse())
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| AppError::ValidationError(format!("更新地址无效：{e}")))?;
        builder = builder
            .endpoints(urls)
            .map_err(|e| AppError::ValidationError(format!("更新地址无效：{e}")))?;
    }
    builder
        .timeout(CHECK_TIMEOUT)
        .configure_client(|client| {
            client
                .connect_timeout(CONNECT_TIMEOUT)
                .read_timeout(READ_TIMEOUT)
        })
        .build()
        .map_err(|e| AppError::InternalError(format!("无法初始化更新：{e}")))
}

/// 镜像上的更新包在 GitHub 上的同名地址；不是镜像地址时返回 None
fn github_fallback(url: &str) -> Option<String> {
    url.strip_prefix(MIRROR_BASE)
        .filter(|rest| !rest.is_empty())
        .map(|rest| format!("{GITHUB_DOWNLOAD_BASE}{rest}"))
}

/// 能否在应用内安装：Linux 只有 AppImage 支持，deb / rpm 装的只提示去下载
fn can_install() -> bool {
    !cfg!(target_os = "linux") || std::env::var_os("APPIMAGE").is_some()
}

/// 检查更新：有新版本返回版本信息（并记下，供 install_update 使用），已是最新返回 None
#[tauri::command]
pub async fn check_for_update(app: AppHandle) -> AppResult<Option<UpdateInfo>> {
    let logger = app.state::<Logger>().inner().clone();
    logger.api_request("check_for_update", None);
    let result = async {
        let update = updater(&app)?
            .check()
            .await
            .map_err(|e| AppError::ExternalServiceError(format!("{CHECK_FAILED}：{e}")))?;
        let info = update.as_ref().map(|u| UpdateInfo {
            version: u.version.clone(),
            current_version: u.current_version.clone(),
            notes: u.body.clone(),
            can_install: can_install(),
        });
        *app.state::<PendingUpdate>().0.lock().unwrap() = update;
        Ok(info)
    }
    .await;
    finish(&logger, "check_for_update", result)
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
        let progress =
            |downloaded: &mut u64, last: &mut Option<u64>, chunk: usize, total: Option<u64>| {
                *downloaded += chunk as u64;
                // 按百分比节流，避免每个数据块都推一次
                let percent = total.map(|t| *downloaded * 100 / t.max(1));
                if percent.is_none() || percent != *last {
                    *last = percent;
                    let _ = on_progress.send(UpdateProgress {
                        downloaded: *downloaded,
                        total,
                    });
                }
            };
        let download = |update: Update| async move {
            let (mut downloaded, mut last) = (0u64, None);
            update
                .download(|c, t| progress(&mut downloaded, &mut last, c, t), || {})
                .await
                .map(|bytes| (update, bytes))
        };
        let downloaded = match download(update.clone()).await {
            Ok(done) => Ok(done),
            Err(e) => match github_fallback(update.download_url.as_str())
                .and_then(|url| url.parse().ok())
            {
                Some(url) => {
                    logger.warn(
                        "UPDATE",
                        "镜像下载失败，改从 GitHub 下载",
                        Some(&format!("{e}；{url}")),
                    );
                    let mut retry = update.clone();
                    retry.download_url = url;
                    download(retry).await
                }
                None => Err(e),
            },
        };
        // 开发版测试用：下载并验签后停下，不真的安装（Windows 上安装会装上正式版并关掉应用）
        #[cfg(debug_assertions)]
        if std::env::var_os("PINDU_UPDATE_NO_INSTALL").is_some() {
            if let Ok((update, bytes)) = &downloaded {
                cancel_update_install();
                logger.info(
                    "UPDATE",
                    &format!(
                        "开发版测试：已从 {} 下载 {} 字节并通过验签，没有安装",
                        update.download_url,
                        bytes.len()
                    ),
                );
                return Err(AppError::ValidationError(
                    "开发版测试：已下载并通过验签，没有安装".to_string(),
                ));
            }
        }
        let installed = match downloaded {
            Ok((update, bytes)) => update.install(bytes),
            Err(e) => Err(e),
        }
        .map_err(|e| AppError::ExternalServiceError(format!("{INSTALL_FAILED}：{e}")));
        match installed {
            Ok(()) => {
                *app.state::<PendingUpdate>().0.lock().unwrap() = None;
                logger.info("UPDATE", &format!("Installed {}", update.version));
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
}
