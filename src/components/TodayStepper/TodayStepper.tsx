import React, { useEffect, useState } from 'react';
import { Check } from 'lucide-react';
import { cn } from '@/lib/utils';
import { calendarService } from '@/services/calendarService';
import { passageService } from '@/services/passageService';
import { practiceKindLabel } from '@/utils/planMethod';
import type { PassageMode } from '@/types/passage';

/** 正在做的这一项 */
export type TodayStepCurrent = { kind: 'words' } | { kind: 'passage'; passageId: number; setId: number | null; mode?: PassageMode };

interface Step {
  key: string;
  /** 练习类型：单词拼读 / 阅读理解 / … */
  kind: string;
  /** 素材名（单词拼读没有） */
  material?: string;
  /** 完整名字（悬停显示） */
  title: string;
  done: boolean;
  current: boolean;
}

/** 今天这个计划的几项练习（单词拼读在前，短文练习按排期），标出做完的与正在做的 */
async function loadSteps(planId: number, current: TodayStepCurrent | null, currentDone: boolean): Promise<Step[]> {
  const [schedules, passages] = await Promise.all([calendarService.getTodayStudySchedules(), passageService.getTodayPassageTasks()]);
  const steps: Step[] = [];
  const schedule = schedules.success ? schedules.data.find((s) => s.plan_id === planId) : undefined;
  const wordsCurrent = current?.kind === 'words';
  if (schedule || wordsCurrent) {
    steps.push({ key: 'words', kind: '单词拼读', title: '单词拼读', done: wordsCurrent ? currentDone : schedule?.status === 'completed', current: wordsCurrent });
  }
  const tasks = passages.success
    ? passages.data.filter((t) => t.planId === planId && !t.awaitingSet).sort((a, b) => a.scheduledDate.localeCompare(b.scheduledDate) || a.itemId - b.itemId)
    : [];
  for (const t of tasks) {
    const isCurrent = current?.kind === 'passage' && current.passageId === t.passageId && current.setId === t.setId && (t.setId === null || current.mode === t.mode);
    const kind = practiceKindLabel(t.mode, t.setId);
    steps.push({ key: `p${t.itemId}`, kind, material: t.title, title: `${kind}《${t.title}》`, done: isCurrent ? currentDone : t.status === 'completed', current: isCurrent });
  }
  // 今天的总结（current 为空）：全部列出；做某一项时它要在今天的计划里才显示步骤条
  return current === null || steps.some((s) => s.current) ? steps : [];
}

export interface TodayStepperProps {
  planId?: number;
  /** 正在做的这一项；null：今天的总结（只列出各项） */
  current: TodayStepCurrent | null;
  /** 正在做的这一项已经做完（结果页）：打勾 */
  currentDone?: boolean;
  /** 正在做的这一项的进度（如「3 / 12」），写在它的名字后面 */
  detail?: React.ReactNode;
  /** 不在今天的计划里（自由练习、补做以前的）时显示的标题 */
  fallback: React.ReactNode;
}

/**
 * 练习页顶栏的「今天」步骤条（D74）：今天这个计划要做的几项——单词拼读、阅读理解、听力理解、词汇理解、朗读——
 * 做完的打勾，正在做的高亮并写「类型 · 素材名」与这一项的进度，其余写素材名。不在今天的计划里时显示 fallback。
 */
export const TodayStepper: React.FC<TodayStepperProps> = ({ planId, current, currentDone = false, detail, fallback }) => {
  const [steps, setSteps] = useState<Step[] | null>(null);
  const currentKey = JSON.stringify(current);
  useEffect(() => {
    if (!planId) return setSteps([]);
    let stale = false;
    void loadSteps(planId, JSON.parse(currentKey) as TodayStepCurrent | null, currentDone).then((s) => !stale && setSteps(s));
    return () => {
      stale = true;
    };
  }, [planId, currentKey, currentDone]);

  if (!steps || steps.length === 0) {
    return (
      <span className="flex min-w-0 items-center gap-2 text-sm">
        <span className="truncate font-medium">{fallback}</span>
        {detail && <span className="shrink-0 text-muted-foreground tabular-nums">{detail}</span>}
      </span>
    );
  }
  return (
    <ol className="flex min-w-0 items-center gap-2 text-sm" aria-label="今天的练习">
      {steps.map((s, i) => (
        <li key={s.key} className={cn('flex min-w-0 items-center gap-2', s.current ? 'shrink-0' : 'shrink')} title={s.title} aria-current={s.current ? 'step' : undefined}>
          {i > 0 && <span className="h-px w-5 shrink-0 bg-border" aria-hidden />}
          <span
            className={cn(
              'flex size-5 shrink-0 items-center justify-center rounded-full text-xs tabular-nums',
              s.current ? 'bg-primary text-primary-foreground' : s.done ? 'bg-primary/15 text-primary' : 'border text-muted-foreground'
            )}
          >
            {s.done ? <Check className="size-3" /> : i + 1}
          </span>
          {/* 正在做的写全「类型 · 素材」，其余只写素材名（同一天几项同类型时分得清；完整名字在悬停提示里） */}
          <span className={cn('truncate', s.current ? 'max-w-72 font-medium' : 'max-w-32 text-muted-foreground')}>
            {s.current ? [s.kind, s.material].filter(Boolean).join(' · ') : (s.material ?? s.kind)}
          </span>
          {s.current && detail && <span className="shrink-0 text-muted-foreground tabular-nums">{detail}</span>}
        </li>
      ))}
    </ol>
  );
};
