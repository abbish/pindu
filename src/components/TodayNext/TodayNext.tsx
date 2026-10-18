import React, { useEffect, useState } from 'react';
import { ArrowRight, Loader2 } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { goTodayStep, todayNextStep, todayStepLabel, type TodayNextStep } from '@/hooks/usePlanPractice';
import type { PracticeContent } from '@/types';
import type { NavigateFn, PassagePracticeReturn } from '@/navigation';

/** 今天这个计划的下一项（null = 还在查） */
export function useTodayNextStep(planId: number | undefined, practiceContent?: PracticeContent): TodayNextStep | null {
  const [next, setNext] = useState<TodayNextStep | null>(null);
  useEffect(() => {
    if (!planId) return;
    let stale = false;
    void todayNextStep(planId, practiceContent).then((r) => !stale && setNext(r));
    return () => {
      stale = true;
    };
  }, [planId, practiceContent]);
  return next;
}

export interface TodayNextProps {
  planId: number;
  /** 已经查好的下一项（页面也要用它时传进来，免得查两次） */
  next?: TodayNextStep | null;
  /** 结果卡片底部的一条：左边写还剩几项与下一项是什么，右边是按钮 */
  footer?: boolean;
  practiceContent?: PracticeContent;
  returnTo: PassagePracticeReturn;
  onNavigate?: NavigateFn;
  /** 今天都做完了时的按钮（如「完成」回到计划） */
  doneLabel: string;
  onDone: () => void;
}

/**
 * 一天的练习连着做（D74）：做完一项后的主按钮。今天还有要做的就是「下一项：…」直接进入，
 * 旁边写还剩几项；都做完了就是 doneLabel。
 */
export const TodayNext: React.FC<TodayNextProps> = ({ planId, next: given, footer, practiceContent, returnTo, onNavigate, doneLabel, onDone }) => {
  const fetched = useTodayNextStep(given === undefined ? planId : undefined, practiceContent);
  const next = given === undefined ? fetched : given;

  if (!next) {
    return (
      <Button disabled>
        <Loader2 className="animate-spin" />
        下一项
      </Button>
    );
  }
  if (footer) {
    const step = next.step;
    return (
      <div className="flex items-center gap-4">
        <p className="min-w-0 flex-1 truncate text-right text-sm">
          {step ? (
            <>
              <span className="text-muted-foreground tabular-nums">今天还有 {next.remaining} 项 · 下一项：</span>
              <span className="font-medium">{todayStepLabel(step)}</span>
            </>
          ) : (
            <span className="text-muted-foreground">今天的练习都做完了</span>
          )}
        </p>
        {step ? (
          <Button size="lg" onClick={() => goTodayStep(step, planId, onNavigate, returnTo)}>
            开始下一项
            <ArrowRight />
          </Button>
        ) : (
          <Button size="lg" variant="outline" onClick={onDone}>
            {doneLabel}
          </Button>
        )}
      </div>
    );
  }
  if (!next.step) {
    return (
      <span className="flex items-center gap-3">
        <span className="text-sm text-muted-foreground">今天的练习都做完了</span>
        <Button onClick={onDone}>{doneLabel}</Button>
      </span>
    );
  }
  const step = next.step;
  const label = todayStepLabel(step);
  return (
    <span className="flex min-w-0 items-center gap-3">
      <span className="shrink-0 text-sm text-muted-foreground tabular-nums">今天还有 {next.remaining} 项</span>
      <Button className="min-w-0 max-w-96" onClick={() => goTodayStep(step, planId, onNavigate, returnTo)} title={label}>
        <span className="truncate">下一项：{label}</span>
        <ArrowRight />
      </Button>
    </span>
  );
};
