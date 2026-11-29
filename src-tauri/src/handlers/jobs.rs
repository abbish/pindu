//! 后台任务命令：列表、取消、移除；退出拦截。任务本身由各功能的 start_* 命令提交（见 jobs.rs）。
//!
//! 退出拦截（关窗 / 菜单「退出」都经 `intercept_quit`，前端确认或存完后调用 `quit_app`）：
//! 1. 有后台任务在跑：发 `quit-requested` 请前端确认，确认后调用 `quit_app`；
//! 2. 有页面登记了还没存的内容（`set_quit_guard`，如考试作答页）：发 `flush-before-quit`，
//!    前端马上保存后调用 `quit_app`；前端 `FLUSH_TIMEOUT` 内没回应就照常退出，不会卡住。
//!
//! 两种都有时先确认、再保存、再退出（确认后的 `quit_app` 发现有登记，先走第 2 步）。

use crate::error::{AppError, AppResult};
use crate::jobs::{Job, Jobs};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// 有任务在跑时请前端确认退出（载荷：任务标题）
pub const QUIT_REQUESTED_EVENT: &str = "quit-requested";
/// 退出前请前端把没存的内容存掉，存完调用 `quit_app`
pub const FLUSH_BEFORE_QUIT_EVENT: &str = "flush-before-quit";
/// 发出 `flush-before-quit` 后最多等多久就照常退出
const FLUSH_TIMEOUT: Duration = Duration::from_secs(4);

/// 退出前要先保存的登记：键 → 登记次数（同一个页面挂两次、撤两次也对得上）；
/// `flushing` 表示已经请前端保存、正在等它调用 `quit_app`
#[derive(Default)]
pub struct QuitGuard {
    inner: Mutex<QuitGuardState>,
}

#[derive(Default)]
struct QuitGuardState {
    keys: HashMap<String, u32>,
    flushing: bool,
}

/// `quit_app` / 关窗时该做什么
#[derive(Debug, PartialEq, Eq)]
enum QuitStep {
    /// 直接退出
    Exit,
    /// 请前端保存（刚开始等）
    Flush,
    /// 已经在等前端保存，什么也不做（超时会退出）
    Wait,
}

impl QuitGuard {
    /// 登记 / 撤销一项没存的内容
    pub fn set(&self, key: &str, active: bool) {
        let mut state = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if active {
            *state.keys.entry(key.to_string()).or_insert(0) += 1;
        } else if let Some(n) = state.keys.get_mut(key) {
            *n -= 1;
            if *n == 0 {
                state.keys.remove(key);
            }
        }
    }

    /// 已经在等前端保存
    fn on_request_is_waiting(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .flushing
    }

    /// 关窗 / 菜单退出（还没确认过）：在等保存时不再重复；有登记时开始等保存
    fn on_request(&self) -> Option<QuitStep> {
        let mut state = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if state.flushing {
            return Some(QuitStep::Wait);
        }
        if state.keys.is_empty() {
            return None;
        }
        state.flushing = true;
        Some(QuitStep::Flush)
    }

    /// 前端调用 `quit_app`（确认过任务 / 存完了）：已经存过就退出，有登记且还没存就先存
    fn on_quit(&self) -> QuitStep {
        let mut state = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if state.flushing || state.keys.is_empty() {
            return QuitStep::Exit;
        }
        state.flushing = true;
        QuitStep::Flush
    }
}

/// 请前端保存，超时兜底退出
fn begin_flush(app: &AppHandle) {
    let _ = app.emit(FLUSH_BEFORE_QUIT_EVENT, ());
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FLUSH_TIMEOUT).await;
        tracing::warn!(
            "退出前请界面保存，{} 秒内没有回应，照常退出",
            FLUSH_TIMEOUT.as_secs()
        );
        app.exit(0);
    });
}

/// 全部任务（最新的在前）；前端启动时取一次，之后只听 `job-updated`
#[tauri::command]
pub async fn list_jobs(app: AppHandle) -> AppResult<Vec<Job>> {
    Ok(app.state::<Jobs>().list())
}

/// 取消任务（排队中的立即结束，运行中的在下一个检查点停下）
#[tauri::command]
pub async fn cancel_job(app: AppHandle, job_id: String) -> AppResult<()> {
    if app.state::<Jobs>().cancel(&job_id) {
        Ok(())
    } else {
        Err(AppError::ValidationError("这个任务已经结束了".to_string()))
    }
}

/// 从列表移除一个已结束的任务
#[tauri::command]
pub async fn remove_job(app: AppHandle, job_id: String) -> AppResult<()> {
    app.state::<Jobs>().remove(&job_id);
    Ok(())
}

/// 清除全部已结束的任务
#[tauri::command]
pub async fn clear_finished_jobs(app: AppHandle) -> AppResult<()> {
    app.state::<Jobs>().clear_finished();
    Ok(())
}

/// 登记 / 撤销「退出前要先保存」的内容（如考试作答页打开期间）；键由页面自己起，登记几次就要撤销几次
#[tauri::command]
pub async fn set_quit_guard(app: AppHandle, key: String, active: bool) -> AppResult<()> {
    app.state::<QuitGuard>().set(&key, active);
    Ok(())
}

/// 前端确认退出（不再检查任务）或存完后调用：还有登记的内容没存时先请前端保存，否则退出
#[tauri::command]
pub async fn quit_app(app: AppHandle) -> AppResult<()> {
    let step = app
        .try_state::<QuitGuard>()
        .map_or(QuitStep::Exit, |g| g.on_quit());
    match step {
        QuitStep::Exit => app.exit(0),
        QuitStep::Flush => begin_flush(&app),
        QuitStep::Wait => {}
    }
    Ok(())
}

/// 关窗 / 退出前调用：返回 true 时调用方阻止这次退出。
/// 有任务在跑时请前端确认；否则有登记的内容没存时请前端保存（存完由前端调用 `quit_app`）
pub fn intercept_quit(app: &AppHandle) -> bool {
    let guard = app.try_state::<QuitGuard>();
    if guard.as_ref().is_some_and(|g| g.on_request_is_waiting()) {
        return true;
    }
    if let Some(jobs) = app.try_state::<Jobs>() {
        let active = jobs.active_titles();
        if !active.is_empty() {
            let _ = app.emit(QUIT_REQUESTED_EVENT, active);
            return true;
        }
    }
    match guard.and_then(|g| g.on_request()) {
        Some(QuitStep::Flush) => {
            begin_flush(app);
            true
        }
        Some(_) => true,
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quit_guard_counts_registrations() {
        let g = QuitGuard::default();
        assert_eq!(g.on_quit(), QuitStep::Exit, "没有登记：直接退出");
        g.set("exam:1", true);
        g.set("exam:1", true);
        g.set("exam:1", false);
        g.set("other", false); // 没登记过的撤销不影响
        assert_eq!(
            g.on_request(),
            Some(QuitStep::Flush),
            "还有一次登记：先保存"
        );
    }

    #[test]
    fn quit_guard_flushes_once_then_exits() {
        let g = QuitGuard::default();
        assert_eq!(g.on_request(), None, "没有登记：不拦");
        g.set("exam:1", true);
        assert_eq!(g.on_request(), Some(QuitStep::Flush));
        assert!(g.on_request_is_waiting());
        assert_eq!(
            g.on_request(),
            Some(QuitStep::Wait),
            "再按一次退出：继续等，不重复发"
        );
        assert_eq!(g.on_quit(), QuitStep::Exit, "前端存完调用 quit_app：退出");
    }

    #[test]
    fn confirmed_quit_flushes_before_exit() {
        // 有后台任务：确认框之后的 quit_app 发现有登记，先保存再退出
        let g = QuitGuard::default();
        g.set("exam:1", true);
        assert!(!g.on_request_is_waiting());
        assert_eq!(g.on_quit(), QuitStep::Flush);
        assert_eq!(g.on_quit(), QuitStep::Exit);
        g.set("exam:1", false);
        assert_eq!(g.on_quit(), QuitStep::Exit);
    }
}
