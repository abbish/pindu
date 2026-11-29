import React, { useEffect, useState } from 'react';
import { BarChart3, MoreHorizontal, Play, X } from 'lucide-react';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card } from '@/components/ui/card';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table';
import { cn } from '@/lib/utils';
import { formatDate, formatWeekday } from '@/utils/datetime';
import { PLAN_EXAM_STATUS, canTakePlanExam } from '@/utils/examDisplay';
import { hasOpenAttempt } from '@/utils/exam';
import { examService } from '@/services/examService';
import type { PlanExamTask } from '@/types/exam';

export interface PlanExamsViewProps {
  /** 这个计划里的模拟考试（按日期） */
  items: PlanExamTask[];
  /** 计划能不能改（没结束）：能改时可以从计划里去掉 */
  editable: boolean;
  /** 打开试卷详情 */
  onOpenExam: (examId: number) => void;
  /** 开始考试（计划里的这场） */
  onStart: (task: PlanExamTask) => void;
  /** 看这场的成绩 */
  onViewResult: (attemptId: number) => void;
  /** 从计划里去掉 */
  onRemove: (task: PlanExamTask) => Promise<void>;
}

/**
 * 计划详情「素材练习」页签里的「模拟考试」：每场的日期、试卷、状态；到期的开始考试，考过的看成绩。
 * 试卷还没出好题时说明，不能考；计划暂停 / 结束时不能考（canTakePlanExam）。
 */
export const PlanExamsView: React.FC<PlanExamsViewProps> = ({ items, editable, onOpenExam, onStart, onViewResult, onRemove }) => {
  const [removing, setRemoving] = useState<number | null>(null);
  const done = items.filter((i) => i.status === 'completed').length;

  // 考到一半离开的（有没交卷的作答）：按钮写「继续考试」。读不到就照常写「开始考试」
  const [resumable, setResumable] = useState<Set<number>>(() => new Set());
  const pendingKey = items
    .filter((i) => i.status !== 'completed')
    .map((i) => `${i.id}:${i.examId}:${i.planId}`)
    .join(',');
  useEffect(() => {
    const pending = items.filter((i) => i.status !== 'completed');
    if (pending.length === 0) return setResumable(new Set());
    let alive = true;
    const examIds = [...new Set(pending.map((i) => i.examId))];
    void Promise.all(examIds.map((id) => examService.getAttempts(id))).then((results) => {
      if (!alive) return;
      const byExam = new Map(examIds.map((id, k) => [id, results[k].success ? results[k].data : []]));
      setResumable(new Set(pending.filter((i) => hasOpenAttempt(byExam.get(i.examId) ?? [], i.planId)).map((i) => i.id)));
    });
    return () => {
      alive = false;
    };
    // 只在要考的场次变了时重读
  }, [pendingKey]);

  return (
    <section className="space-y-3">
      <h3 className="text-base font-semibold">
        模拟考试 <span className="text-sm font-normal text-muted-foreground tabular-nums">已考 {done} / {items.length} 场</span>
      </h3>
      <Card className="gap-0 p-0">
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead className="w-32 pl-4">日期</TableHead>
              <TableHead>试卷</TableHead>
              <TableHead className="w-48">状态</TableHead>
              <TableHead className="w-48 pr-4 text-right">操作</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {items.map((item) => {
              const status = PLAN_EXAM_STATUS[item.status];
              const canTake = canTakePlanExam(item);
              return (
                <TableRow key={item.id} className={cn(item.status === 'due' && 'bg-accent/30')}>
                  <TableCell className="pl-4 tabular-nums">
                    {formatDate(item.scheduledDate)}
                    <span className="ml-1 text-xs text-muted-foreground">{formatWeekday(item.scheduledDate)}</span>
                  </TableCell>
                  <TableCell>
                    <button type="button" className="block max-w-full truncate text-left font-medium hover:underline" onClick={() => onOpenExam(item.examId)}>
                      {item.title}
                    </button>
                    {item.examStatus === 'draft' && <div className="text-xs text-muted-foreground">还没出好题</div>}
                  </TableCell>
                  <TableCell>
                    <div className="flex flex-wrap items-center gap-1.5">
                      <Badge variant="outline" className={cn('border-transparent font-normal', status.className)}>
                        {status.label}
                      </Badge>
                      {item.completedAt && <span className="text-xs text-muted-foreground">{formatDate(item.completedAt)}</span>}
                    </div>
                  </TableCell>
                  <TableCell className="pr-4 text-right">
                    <div className="flex items-center justify-end gap-1">
                      {item.status === 'completed' && item.attemptId !== null ? (
                        <Button size="sm" variant="outline" onClick={() => item.attemptId !== null && onViewResult(item.attemptId)}>
                          <BarChart3 />
                          看成绩
                        </Button>
                      ) : (
                        canTake && (
                          <Button size="sm" onClick={() => onStart(item)}>
                            <Play />
                            {resumable.has(item.id) ? '继续考试' : '开始考试'}
                          </Button>
                        )
                      )}
                      {editable && (
                        <DropdownMenu>
                          <DropdownMenuTrigger asChild>
                            <Button variant="ghost" size="icon" className="size-8" aria-label="更多操作" disabled={removing !== null}>
                              <MoreHorizontal />
                            </Button>
                          </DropdownMenuTrigger>
                          <DropdownMenuContent align="end">
                            <DropdownMenuItem
                              onSelect={async () => {
                                setRemoving(item.id);
                                await onRemove(item);
                                setRemoving(null);
                              }}
                            >
                              <X />
                              从计划里去掉
                            </DropdownMenuItem>
                          </DropdownMenuContent>
                        </DropdownMenu>
                      )}
                    </div>
                  </TableCell>
                </TableRow>
              );
            })}
          </TableBody>
        </Table>
      </Card>
    </section>
  );
};
