import type { SetupStep } from '@/navigation';
import type { SetupStatus } from '@/types/setup';

/** 向导的各屏：欢迎 → 你是谁 → 连接 AI 服务 → 朗读声音 → 开口说 → 准备好了 */
export const SETUP_STEPS: readonly SetupStep[] = ['welcome', 'learner', 'ai', 'speech', 'speak', 'done'];

/** 还没准备好的那几屏（向导结束时记进「跳过的步骤」，「完成设置」清单按它提示） */
export function unfinishedSteps(status: SetupStatus): SetupStep[] {
  const out: SetupStep[] = [];
  if (!status.ai.ready) out.push('ai');
  if (!status.speechReady) out.push('speech');
  const m = status.localModels;
  // 这台电脑跑不了本机模型时，开口说不算没准备好
  if (m.supported && (!m.dictation || !m.pronunciation)) out.push('speak');
  return out;
}
