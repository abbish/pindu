import React, { useEffect, useState } from 'react';
import { Clock, Loader2 } from 'lucide-react';
import { formatDuration } from '@/utils/datetime';
import { cn } from '@/lib/utils';
import { remainingMs } from './paper';

export interface ExamClockProps {
  /** 整张卷子已用多少毫秒（每次刷新时调用） */
  elapsed: () => number;
  /** 考试时长（秒）；null 时显示已用时间 */
  limitSec: number | null;
  /** 正在保存后离开：显示转圈 */
  busy?: boolean;
  /** 倒数到 0（兜底：调用方另有一次性的定时器） */
  onTimeUp?: () => void;
}

/** 顶栏的计时：自己每秒刷新，不让整张卷子跟着重渲染 */
export const ExamClock: React.FC<ExamClockProps> = ({ elapsed, limitSec, busy, onTimeUp }) => {
  const [, setTick] = useState(0);
  useEffect(() => {
    const timer = window.setInterval(() => setTick((n) => n + 1), 1000);
    return () => window.clearInterval(timer);
  }, []);
  const used = elapsed();
  const remaining = remainingMs(limitSec, used);
  const done = remaining === 0;
  useEffect(() => {
    if (done) onTimeUp?.();
  }, [done, onTimeUp]);
  const warn = remaining != null && remaining < 60_000 ? 'text-destructive' : remaining != null && remaining < 5 * 60_000 ? 'text-warning' : 'text-muted-foreground';
  return (
    <span className={cn('inline-flex items-center gap-1.5 text-sm tabular-nums', warn)} title={remaining != null ? '剩余时间' : '已用时间'}>
      {busy ? <Loader2 className="size-4 animate-spin" /> : <Clock className="size-4" />}
      {formatDuration(remaining ?? used, 'clock')}
    </span>
  );
};
