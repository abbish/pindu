import React, { useEffect, useState } from 'react';
import { Loader2 } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { Skeleton } from '@/components/ui/skeleton';
import { InlineError } from '@/components/InlineError';
import { useToast } from '@/components/Toast/ToastContainer';
import { useToday } from '@/hooks/useToday';
import { examService } from '@/services/examService';
import { studyService } from '@/services/studyService';
import { PLAN_STATUS } from '@/types/study';
import type { UnifiedStudyPlanStatus } from '@/types';
import type { PlanExamTask } from '@/types/exam';
import { examStatusText } from '@/utils/exam';
import { isDateNotBefore, isOpenPlanStatus } from '@/utils/examDisplay';

export interface AddExamToPlanDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /**
   * 固定的一边：从试卷详情打开时给 exam（选计划），从计划详情打开时给 plan（选试卷）。
   * 两边都给时只选日期（改日期）。
   */
  exam?: { id: number; title: string };
  plan?: { id: number; name: string };
  /** 加好之后（后端返回这个计划里的模拟考试） */
  onAdded?: (tasks: PlanExamTask[]) => void;
}

interface Option {
  id: number;
  label: string;
  hint: string;
}

/**
 * 把一份试卷排进学习计划的某一天：试卷详情的「放进学习计划…」与计划详情的「加入模拟考试…」共用。
 * 只列没结束的计划（草稿 / 待开始 / 进行中 / 已暂停）；日期默认今天，不能早于今天。
 */
export const AddExamToPlanDialog: React.FC<AddExamToPlanDialogProps> = ({ open, onOpenChange, exam, plan, onAdded }) => {
  const toast = useToast();
  const today = useToday();
  const [options, setOptions] = useState<Option[] | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [selected, setSelected] = useState<string>('');
  const [date, setDate] = useState(today);
  const [dateError, setDateError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  /** 要选的是计划还是试卷（两边都固定时不用选） */
  const picking: 'plan' | 'exam' | null = exam && plan ? null : exam ? 'plan' : 'exam';
  const examId = exam?.id;
  const planId = plan?.id;

  useEffect(() => {
    if (!open) return;
    setDate(today);
    setDateError(null);
    setError(null);
    setSelected('');
    setOptions(null);
    setLoadError(null);
    if (!picking) return;
    let stale = false;
    (async () => {
      if (picking === 'plan') {
        const [plans, inPlans] = await Promise.all([studyService.getAllStudyPlans(), examId ? examService.getExamPlans(examId) : null]);
        if (stale) return;
        if (!plans.success) return setLoadError(plans.error);
        const already = new Set(inPlans?.success ? inPlans.data.map((t) => t.planId) : []);
        const list = plans.data
          .filter((p) => isOpenPlanStatus(p.unified_status))
          .map((p) => ({
            id: p.id,
            label: p.name,
            hint: [PLAN_STATUS[p.unified_status as UnifiedStudyPlanStatus]?.label, already.has(p.id) ? '已在计划里，改日期' : ''].filter(Boolean).join(' · '),
          }));
        setOptions(list);
        // 只有一个能放的计划：直接选上
        if (list.length === 1) setSelected(String(list[0].id));
      } else {
        const [exams, inPlan] = await Promise.all([examService.getExams(), planId ? examService.getPlanExams(planId) : null]);
        if (stale) return;
        if (!exams.success) return setLoadError(exams.error);
        const already = new Set(inPlan?.success ? inPlan.data.map((t) => t.examId) : []);
        setOptions(exams.data.map((e) => ({ id: e.id, label: e.title, hint: [examStatusText(e), already.has(e.id) ? '已在计划里，改日期' : ''].filter(Boolean).join(' · ') })));
      }
    })();
    return () => {
      stale = true;
    };
  }, [open, picking, examId, planId, today]);

  const submit = async () => {
    const targetPlan = plan?.id ?? (picking === 'plan' && selected ? Number(selected) : null);
    const targetExam = exam?.id ?? (picking === 'exam' && selected ? Number(selected) : null);
    if (targetPlan === null || targetExam === null) {
      setError(picking === 'plan' ? '先选一个学习计划' : '先选一份试卷');
      return;
    }
    if (!isDateNotBefore(date, today)) {
      setDateError('日期不能早于今天');
      return;
    }
    setDateError(null);
    setError(null);
    setSaving(true);
    const result = await examService.addToPlan({ planId: targetPlan, examId: targetExam, scheduledDate: date });
    setSaving(false);
    if (!result.success) {
      setError(result.error);
      return;
    }
    const name = picking === 'plan' ? options?.find((o) => o.id === targetPlan)?.label : plan?.name;
    const title = picking === 'exam' ? options?.find((o) => o.id === targetExam)?.label : exam?.title;
    toast.showSuccess(picking === 'exam' ? `已加入「${title ?? '试卷'}」` : `已放进「${name ?? '学习计划'}」`);
    onAdded?.(result.data);
    onOpenChange(false);
  };

  return (
    <Dialog open={open} onOpenChange={(o) => !saving && onOpenChange(o)}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>{picking === 'plan' ? '放进学习计划' : picking === 'exam' ? '加入模拟考试' : '改考试日期'}</DialogTitle>
          <DialogDescription className="truncate">{exam?.title ?? plan?.name}</DialogDescription>
        </DialogHeader>

        <div className="space-y-4">
          {picking && (
            <div className="space-y-2">
              <Label htmlFor="add-exam-target">{picking === 'plan' ? '学习计划' : '试卷'}</Label>
              {loadError ? (
                <InlineError title={picking === 'plan' ? '无法加载学习计划' : '无法加载试卷'}>{loadError}</InlineError>
              ) : options === null ? (
                <Skeleton className="h-9 w-full" />
              ) : options.length === 0 ? (
                <p className="text-sm text-muted-foreground">{picking === 'plan' ? '没有可以放进去的学习计划（已结束的计划不能再加考试）' : '试卷库里还没有试卷'}</p>
              ) : (
                <Select value={selected} onValueChange={setSelected}>
                  <SelectTrigger id="add-exam-target" className="w-full">
                    <SelectValue placeholder={picking === 'plan' ? '选一个学习计划' : '选一份试卷'} />
                  </SelectTrigger>
                  <SelectContent>
                    {options.map((o) => (
                      <SelectItem key={o.id} value={String(o.id)}>
                        {o.hint ? `${o.label} · ${o.hint}` : o.label}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              )}
            </div>
          )}
          <div className="space-y-2">
            <Label htmlFor="add-exam-date">考试日期</Label>
            <Input id="add-exam-date" type="date" min={today} value={date} onChange={(e) => setDate(e.target.value)} className="w-44 tabular-nums" aria-invalid={dateError ? true : undefined} />
            {dateError && <p className="text-xs text-destructive">{dateError}</p>}
          </div>
          {error && <InlineError title={picking === 'exam' ? '无法加入模拟考试' : '无法放进学习计划'}>{error}</InlineError>}
        </div>

        <DialogFooter>
          <Button variant="outline" onClick={() => onOpenChange(false)} disabled={saving}>
            取消
          </Button>
          <Button onClick={() => void submit()} disabled={saving || !!loadError}>
            {saving && <Loader2 className="animate-spin" />}
            {picking === 'plan' ? '放进计划' : picking === 'exam' ? '加入计划' : '保存日期'}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
};
