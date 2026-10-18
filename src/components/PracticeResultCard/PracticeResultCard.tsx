import React from 'react';
import { Trophy } from 'lucide-react';
import { Card } from '@/components/ui/card';
import { cn } from '@/lib/utils';
import type { PracticeGrade } from '@/utils/practiceGrade';
import type { TodayNextStep } from '@/hooks/usePlanPractice';

export interface PracticeMetric {
  label: string;
  value: string;
  /** 悬停说明 */
  title?: string;
}

export interface PracticeResultCardProps {
  grade: PracticeGrade;
  title: string;
  /** 标题下面的说明（跳过了几个、加练、评分出错等），没有就不显示 */
  notes?: React.ReactNode[];
  /** 右边的成绩数字 */
  metrics: PracticeMetric[];
  /** 这种练习自己的工具（只看错题、AI 老师点评、再做一次），一排小按钮 */
  tools?: React.ReactNode;
  /** 底部一条：计划里是「下一项」，自由练习是完成 */
  footer?: React.ReactNode;
}

/** 结果卡片的标题（D80）：计划里今天还有下一项时说这一项做完了；今天都做完了就说今天完成 */
export function resultTitle(kind: string, next: TodayNextStep | null | undefined): string {
  return next && !next.step ? '今天的练习都完成了' : `${kind}完成`;
}

/**
 * 各种练习做完后的结果卡片（D80，单词拼读与阅读 / 听力 / 词汇理解共用）：
 * 上层等级、标题、说明、成绩；中间是这种练习的工具；底部是接下来做什么。
 */
export const PracticeResultCard: React.FC<PracticeResultCardProps> = ({ grade, title, notes = [], metrics, tools, footer }) => (
  <Card className="gap-0 p-0">
    <div className="flex items-center gap-6 p-6">
      <div className={cn('flex size-20 shrink-0 items-center justify-center rounded-2xl text-3xl font-bold', grade.className)} title={grade.description}>
        {grade.level}
      </div>
      <div className="min-w-0 flex-1 space-y-1">
        <h1 className="flex items-center gap-2 text-2xl font-semibold tracking-tight">
          <Trophy className="size-6 text-warning" />
          {title}
        </h1>
        {notes.filter(Boolean).map((n, i) => (
          <div key={i} className="text-sm text-muted-foreground">
            {n}
          </div>
        ))}
      </div>
      <div className="flex gap-8 text-center">
        {metrics.map((m) => (
          <div key={m.label} title={m.title}>
            <div className="text-2xl font-semibold tabular-nums">{m.value}</div>
            <div className="text-xs text-muted-foreground">{m.label}</div>
          </div>
        ))}
      </div>
    </div>
    {tools && <div className="flex flex-wrap items-center gap-2 border-t px-6 py-3">{tools}</div>}
    {footer && <div className="border-t bg-muted/30 px-6 py-4">{footer}</div>}
  </Card>
);
