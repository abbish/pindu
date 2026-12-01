import { useEffect, useSyncExternalStore } from 'react';
import { NEEDS_AI_EVENT, SETUP_CHANGED_EVENT } from '@/api/client';
import { useOnJobFinished } from '@/hooks/useJobs';
import type { Route } from '@/navigation';
import { setupService } from '@/services/setupService';
import type { SetupStatus } from '@/types/setup';

/**
 * 设置现状（AI 服务、朗读、本机模型、学习者、向导记录）的全局缓存：
 * 「完成设置」清单、需要 AI 的入口共用，读一次大家都更新。用到它的组件挂上时刷新一次，
 * 本机模型下载完、任何地方改了 AI 服务 / 朗读 / 本机模型 / 学习者（SETUP_CHANGED_EVENT）也刷新。
 */
let current: SetupStatus | null = null;
let inflight: Promise<SetupStatus | null> | null = null;
const listeners = new Set<() => void>();

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

/** 重新读现状；同时有几处要读时只读一次。读不到时返回 null（保留上一次的） */
export function refreshSetupStatus(): Promise<SetupStatus | null> {
  inflight ??= setupService.getStatus().then((r) => {
    inflight = null;
    if (!r.success) return null;
    current = r.data;
    listeners.forEach((l) => l());
    return r.data;
  });
  return inflight;
}

// 设置页等任何地方改了相关设置：有人在用现状时重读
if (typeof window !== 'undefined') {
  window.addEventListener(SETUP_CHANGED_EVENT, () => {
    if (listeners.size > 0) void refreshSetupStatus();
  });
}

/** 下载完会改变现状的后台任务（本机模型） */
const MODEL_JOBS = new Set(['dictation_model', 'pronunciation_model', 'local_tts_model']);

export function useSetupStatus(): SetupStatus | null {
  const status = useSyncExternalStore(subscribe, () => current);
  useEffect(() => {
    void refreshSetupStatus();
  }, []);
  useOnJobFinished((job) => {
    if (MODEL_JOBS.has(job.kind)) void refreshSetupStatus();
  });
  return status;
}

/** NEEDS_AI_EVENT 的 detail：连好以后回到哪里（没有时回到当前页面） */
export interface NeedsAiDetail {
  returnTo?: Route;
}

/** 请用户先连接 AI 服务（App 级的引导弹窗打开） */
export function requestAiSetup(returnTo?: Route) {
  window.dispatchEvent(new CustomEvent<NeedsAiDetail>(NEEDS_AI_EVENT, { detail: { returnTo } }));
}

/** 整页都要靠 AI 的页面：没连 AI 服务时不打开，先弹出连接引导（连好后直接进去） */
export function needsAi(route: Route): boolean {
  switch (route.page) {
    case 'create-passage':
    case 'import-passage':
    case 'create-exam':
      return true;
    case 'dialogue-practice':
      // 回看以前的练习不用 AI
      return !route.params?.dialogueId;
    default:
      return false;
  }
}

/** 现在能不能打开这个页面：要 AI 的页面重新读一次现状（可能刚在设置里连上）；读不到时放行 */
export async function canOpen(route: Route): Promise<boolean> {
  if (!needsAi(route)) return true;
  const status = (await refreshSetupStatus()) ?? current;
  return !status || status.ai.ready;
}
