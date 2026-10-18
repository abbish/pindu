import { useCallback, useEffect, useRef } from 'react';

/** 现在算不算在用这个页面：窗口没最小化、没被挡住，而且是当前在用的应用（切到别的应用时窗口可能还露着） */
const isActive = () => document.visibilityState === 'visible' && document.hasFocus();

/**
 * 页面打开以来的有效时长（毫秒）：窗口在前台、拼读是当前在用的应用时才计时；最小化、切到别的应用时停下。
 * 只朗读的计划任务「读完了」时把它记下来，算进练习时长（BUG08；BUG11：切到别的应用但窗口还露着时也要停）。
 */
export function useActiveTime(): () => number {
  const totalRef = useRef(0);
  const sinceRef = useRef<number | null>(isActive() ? performance.now() : null);
  useEffect(() => {
    const update = () => {
      if (isActive()) {
        if (sinceRef.current === null) sinceRef.current = performance.now();
      } else if (sinceRef.current !== null) {
        totalRef.current += performance.now() - sinceRef.current;
        sinceRef.current = null;
      }
    };
    document.addEventListener('visibilitychange', update);
    window.addEventListener('focus', update);
    window.addEventListener('blur', update);
    return () => {
      document.removeEventListener('visibilitychange', update);
      window.removeEventListener('focus', update);
      window.removeEventListener('blur', update);
    };
  }, []);
  return useCallback(() => Math.round(totalRef.current + (sinceRef.current === null ? 0 : performance.now() - sinceRef.current)), []);
}
