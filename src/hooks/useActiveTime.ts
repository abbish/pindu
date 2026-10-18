import { useCallback, useEffect, useRef } from 'react';

/**
 * 页面打开以来的有效时长（毫秒）：窗口在前台才计时，切到别的应用或最小化时停下。
 * 只朗读的计划任务「读完了」时把它记下来，算进练习时长（BUG08）。
 */
export function useActiveTime(): () => number {
  const totalRef = useRef(0);
  const sinceRef = useRef<number | null>(document.visibilityState === 'visible' ? performance.now() : null);
  useEffect(() => {
    const onChange = () => {
      if (document.visibilityState === 'visible') {
        if (sinceRef.current === null) sinceRef.current = performance.now();
      } else if (sinceRef.current !== null) {
        totalRef.current += performance.now() - sinceRef.current;
        sinceRef.current = null;
      }
    };
    document.addEventListener('visibilitychange', onChange);
    return () => document.removeEventListener('visibilitychange', onChange);
  }, []);
  return useCallback(() => Math.round(totalRef.current + (sinceRef.current === null ? 0 : performance.now() - sinceRef.current)), []);
}
