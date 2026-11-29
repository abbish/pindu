import { useEffect, useRef } from 'react';
import { listen } from '@tauri-apps/api/event';
import { apiClient } from '@/api/client';
import { jobService } from '@/services/jobService';

/** 后端请界面在退出前保存（handlers/jobs.rs::FLUSH_BEFORE_QUIT_EVENT） */
const FLUSH_BEFORE_QUIT_EVENT = 'flush-before-quit';
/** 每项保存最多等多久（后端另有 4 秒兜底，超时照常退出） */
const FLUSH_WAIT_MS = 3000;

type Entry = { key: string; flush: () => Promise<unknown> };
const entries = new Set<Entry>();
let listening = false;

function withTimeout(task: Promise<unknown>, ms: number): Promise<unknown> {
  return Promise.race([task, new Promise((resolve) => window.setTimeout(resolve, ms))]);
}

/** 收到 flush-before-quit：把登记的内容都存一次（各自限时），然后告诉后端可以退出了 */
function ensureListener() {
  if (listening) return;
  listening = true;
  void listen(FLUSH_BEFORE_QUIT_EVENT, async () => {
    const list = [...entries];
    const results = await Promise.allSettled(list.map((e) => withTimeout(e.flush(), FLUSH_WAIT_MS)));
    results.forEach((r, i) => {
      if (r.status === 'rejected') apiClient.log('WARN', 'quit', `退出前没能保存：${list[i].key}`, String(r.reason));
    });
    const quit = await jobService.quit();
    if (!quit.success) apiClient.log('WARN', 'quit', '退出前保存后没能退出', quit.error);
  });
}

/**
 * 页面上有没存的内容时登记（`active` 为 true 期间）：关窗或退出应用时，后端先发 flush-before-quit，
 * 这里调用 `flush` 存一次再退出；没有后台任务时也拦（见 handlers/jobs.rs 的退出拦截）。
 * `key` 只用于后端计数与日志，同一个键可以登记多次（各自撤销）。
 */
export function useQuitGuard(key: string, active: boolean, flush: () => Promise<unknown>): void {
  const flushRef = useRef(flush);
  flushRef.current = flush;
  useEffect(() => {
    if (!active) return;
    const entry: Entry = { key, flush: () => flushRef.current() };
    entries.add(entry);
    ensureListener();
    void jobService.setQuitGuard(key, true).then((r) => {
      if (!r.success) apiClient.log('WARN', 'quit', `没能登记退出前保存：${key}`, r.error);
    });
    return () => {
      entries.delete(entry);
      void jobService.setQuitGuard(key, false);
    };
  }, [key, active]);
}
