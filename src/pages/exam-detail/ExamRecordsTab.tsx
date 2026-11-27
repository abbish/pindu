import React, { useCallback, useEffect, useState } from 'react';
import { ClipboardList } from 'lucide-react';
import { Badge } from '@/components/ui/badge';
import { Card } from '@/components/ui/card';
import { Skeleton } from '@/components/ui/skeleton';
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';
import { EmptyState } from '@/components/EmptyState/EmptyState';
import { InlineError } from '@/components/InlineError';
import { Button } from '@/components/ui/button';
import { cn } from '@/lib/utils';
import { examService } from '@/services/examService';
import { formatDate, formatDateTime, formatWeekday } from '@/utils/datetime';
import { ATTEMPT_STATUS, PLAN_EXAM_STATUS, attemptScoreText, attemptTrend, reportedText, sectionScoresText } from '@/utils/examDisplay';
import { PLAN_STATUS } from '@/types/study';
import type { UnifiedStudyPlanStatus } from '@/types';
import type { ExamAttemptBrief, PlanExamTask } from '@/types/exam';
import type { NavigateFn } from '@/navigation';

export interface ExamRecordsTabProps {
  examId: number;
  /** 变了就重新读（如刚放进了计划、作答结束回来） */
  reloadKey: number;
  onNavigate: NavigateFn;
}

/** 已交卷各次的得分率（按时间先后的柱子） */
const Trend: React.FC<{ attempts: ExamAttemptBrief[] }> = ({ attempts }) => {
  const points = attemptTrend(attempts);
  if (points.length === 0) return null;
  const last = points[points.length - 1];
  return (
    <Card className="gap-3 p-5">
      <div className="flex items-baseline justify-between">
        <h2 className="text-sm font-semibold">得分率</h2>
        <span className="text-xs text-muted-foreground">
          最近一次 <span className="text-base font-semibold text-foreground tabular-nums">{Math.round(last.ratio * 100)}%</span>
        </span>
      </div>
      <div className="flex h-24 items-end gap-1.5" aria-label="已交卷各次的得分率">
        {points.map((p) => (
          <Tooltip key={p.id}>
            <TooltipTrigger asChild>
              <div className="flex h-full max-w-10 min-w-3 flex-1 items-end">
                <div className="w-full rounded-t-sm bg-chart-1" style={{ height: `${Math.max(4, p.ratio * 100)}%` }} />
              </div>
            </TooltipTrigger>
            <TooltipContent>
              {formatDate(p.at)} · {Math.round(p.ratio * 100)}%
            </TooltipContent>
          </Tooltip>
        ))}
      </div>
    </Card>
  );
};

/**
 * 「成绩记录」页签：得分率趋势 → 每次作答（日期、状态、总分、参考分、各部分）→ 在哪些学习计划里。
 * 点一行打开那次作答（没交卷的接着考，交了卷的看成绩报告）。
 */
export const ExamRecordsTab: React.FC<ExamRecordsTabProps> = ({ examId, reloadKey, onNavigate }) => {
  const [attempts, setAttempts] = useState<ExamAttemptBrief[] | null>(null);
  const [plans, setPlans] = useState<PlanExamTask[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    setError(null);
    const [a, p] = await Promise.all([examService.getAttempts(examId), examService.getExamPlans(examId)]);
    if (a.success) setAttempts(a.data);
    else setError(a.error);
    // 次要信息：读不到时不显示这一节
    setPlans(p.success ? p.data : []);
  }, [examId]);

  useEffect(() => {
    void load();
  }, [load, reloadKey]);

  if (error) {
    return (
      <InlineError
        title="无法加载成绩记录"
        actions={
          <Button size="sm" variant="outline" onClick={() => void load()}>
            重试
          </Button>
        }
      >
        {error}
      </InlineError>
    );
  }
  if (attempts === null) return <Skeleton className="h-64 rounded-xl" />;

  /** 新的在前 */
  const rows = [...attempts].reverse();

  return (
    <div className="flex flex-col gap-4">
      <Trend attempts={attempts} />

      {rows.length === 0 ? (
        <EmptyState icon={<ClipboardList />} title="还没有考过" description="考完一次，成绩会记在这里" />
      ) : (
        <Card className="gap-0 p-0">
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead className="w-44 pl-4">日期</TableHead>
                <TableHead className="w-36">状态</TableHead>
                <TableHead className="w-28">总分</TableHead>
                <TableHead className="w-40">参考分</TableHead>
                <TableHead className="pr-4">各部分</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {rows.map((a) => (
                <TableRow
                  key={a.id}
                  className="cursor-default"
                  tabIndex={0}
                  onClick={() => onNavigate('exam-practice', { attemptId: a.id })}
                  onKeyDown={(e) => e.key === 'Enter' && onNavigate('exam-practice', { attemptId: a.id })}
                >
                  <TableCell className="pl-4 tabular-nums">{formatDateTime(a.submittedAt ?? a.startedAt)}</TableCell>
                  <TableCell>
                    <span className={cn('text-sm', a.status === 'in_progress' ? 'font-medium text-primary' : a.status === 'submitted' ? 'text-muted-foreground' : '')}>{ATTEMPT_STATUS[a.status]}</span>
                  </TableCell>
                  <TableCell className="tabular-nums">{attemptScoreText(a)}</TableCell>
                  <TableCell className="text-sm">{reportedText(a) || <span className="text-muted-foreground">—</span>}</TableCell>
                  <TableCell className="max-w-0 truncate pr-4 text-sm text-muted-foreground" title={sectionScoresText(a)}>
                    {a.status === 'in_progress' ? '' : sectionScoresText(a)}
                  </TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        </Card>
      )}

      {plans && plans.length > 0 && (
        <section className="space-y-3">
          <h2 className="text-base font-semibold">在这些计划里</h2>
          <Card className="gap-0 p-0">
            <Table>
              <TableBody>
                {plans.map((t) => {
                  const planStatus = PLAN_STATUS[t.planStatus as UnifiedStudyPlanStatus];
                  const status = PLAN_EXAM_STATUS[t.status];
                  return (
                    <TableRow key={t.id} className="cursor-default" tabIndex={0} onClick={() => onNavigate('plan-detail', { planId: t.planId })} onKeyDown={(e) => e.key === 'Enter' && onNavigate('plan-detail', { planId: t.planId })}>
                      <TableCell className="pl-4">
                        <span className="font-medium">{t.planName}</span>
                        {planStatus && (
                          <Badge variant="outline" className={cn('ml-2 border-transparent font-normal', planStatus.badgeClass)}>
                            {planStatus.label}
                          </Badge>
                        )}
                      </TableCell>
                      <TableCell className="w-36 tabular-nums">
                        {formatDate(t.scheduledDate)}
                        <span className="ml-1 text-xs text-muted-foreground">{formatWeekday(t.scheduledDate)}</span>
                      </TableCell>
                      <TableCell className="w-32 pr-4 text-right">
                        <Badge variant="outline" className={cn('border-transparent font-normal', status.className)}>
                          {status.label}
                        </Badge>
                      </TableCell>
                    </TableRow>
                  );
                })}
              </TableBody>
            </Table>
          </Card>
        </section>
      )}
    </div>
  );
};
