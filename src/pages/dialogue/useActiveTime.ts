import { useCallback, useEffect, useRef } from 'react';
import { dialogueService } from '@/services/dialogueService';
import { activeStep } from '@/utils/dialogueTime';

/** 多久计一次（毫秒） */
const TICK_MS = 5000;
/** 攒到多少交一次（毫秒） */
const FLUSH_MS = 60 * 1000;

/**
 * 对话练习的有效时长：页面可见、学生在操作或老师在回答时计时，攒够一分钟、页面隐藏或离开时交给后端（计入学习时长）。
 * 返回 `touch`：学生操作时调用（打字、点按钮、说话）。
 */
export function useActiveTime(dialogueId: string | null, running: boolean) {
  const lastActive = useRef(Date.now());
  const lastTick = useRef(Date.now());
  const pending = useRef(0);
  const runningRef = useRef(running);
  runningRef.current = running;

  const flush = useCallback((id: string | null) => {
    const ms = Math.round(pending.current);
    if (!id || ms <= 0) return;
    pending.current = 0;
    // 交不上（如这次练习已被删除）只丢掉这一段，不打扰学生
    void dialogueService.addTime(id, ms);
  }, []);

  useEffect(() => {
    if (!dialogueId) return;
    lastTick.current = Date.now();
    lastActive.current = Date.now();
    const tick = () => {
      const now = Date.now();
      pending.current += activeStep(lastTick.current, now, lastActive.current, runningRef.current, document.visibilityState === 'visible');
      lastTick.current = now;
      if (pending.current >= FLUSH_MS) flush(dialogueId);
    };
    const timer = window.setInterval(tick, TICK_MS);
    const onVisibility = () => {
      tick();
      if (document.visibilityState !== 'visible') flush(dialogueId);
    };
    document.addEventListener('visibilitychange', onVisibility);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener('visibilitychange', onVisibility);
      tick();
      flush(dialogueId);
    };
  }, [dialogueId, flush]);

  return useCallback(() => {
    lastActive.current = Date.now();
  }, []);
}
