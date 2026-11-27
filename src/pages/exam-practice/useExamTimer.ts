import { useCallback, useEffect, useRef, useState } from 'react';

/**
 * 各部分已用时间（毫秒）：从上次保存的 `sectionElapsed` 接着算，只有当前部分在走，每秒刷新一次界面。
 * 换部分时把这一段记到上一部分名下；`snapshot()` 给出要保存的各部分用时（键是部分编号的字符串）。
 */
export function useExamTimer(initial: Record<string, number>, current: number | null) {
  const baseRef = useRef<Record<string, number>>({ ...initial });
  const currentRef = useRef(current);
  const sinceRef = useRef(performance.now());
  const [, setTick] = useState(0);

  /** 把当前部分从上次记账到现在的时间记上 */
  const commit = useCallback(() => {
    const now = performance.now();
    const id = currentRef.current;
    if (id != null) {
      const key = String(id);
      baseRef.current[key] = (baseRef.current[key] ?? 0) + (now - sinceRef.current);
    }
    sinceRef.current = now;
  }, []);

  // 换部分：前一段算上一部分的
  useEffect(() => {
    if (currentRef.current === current) return;
    commit();
    currentRef.current = current;
  }, [current, commit]);

  useEffect(() => {
    const timer = window.setInterval(() => setTick((n) => n + 1), 1000);
    return () => window.clearInterval(timer);
  }, []);

  /** 某一部分已用多少毫秒（当前部分含正在走的这一段） */
  const elapsedOf = useCallback((sectionId: number) => {
    const base = baseRef.current[String(sectionId)] ?? 0;
    return sectionId === currentRef.current ? base + (performance.now() - sinceRef.current) : base;
  }, []);

  /** 要保存的各部分用时（取整毫秒） */
  const snapshot = useCallback((): Record<string, number> => {
    commit();
    return Object.fromEntries(Object.entries(baseRef.current).map(([k, v]) => [k, Math.round(v)]));
  }, [commit]);

  return { elapsedOf, snapshot };
}
