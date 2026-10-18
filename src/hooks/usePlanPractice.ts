import { useCallback } from 'react';
import { useToast } from '@/components/Toast/ToastContainer';
import { studyService } from '@/services/studyService';
import { calendarService } from '@/services/calendarService';
import { passageService } from '@/services/passageService';
import { pickPracticeSchedule } from '@/utils/schedulePick';
import { formatDate, localToday } from '@/utils/datetime';
import { nextStepOf } from '@/utils/planToday';
import type { NavigateFn, PassagePracticeReturn } from '@/navigation';
import type { PracticeContent, StudyPlanWithProgress } from '@/types';
import type { TodayPassageTask } from '@/types/passage';
import { practiceKindLabel } from '@/utils/planMethod';

/**
 * 从计划卡片“开始 / 继续学习”：接着做这个计划今天还没做完的（规则见 `utils/planToday.ts::nextStepOf`）——
 * 今天的单词没练完 → 单词拼读；单词练完或只练短文 → 到期的那篇短文（有题组进练习，只朗读进朗读页）；
 * 都没有 → 单词计划进入该练的日程，只练短文的计划打开详情。
 * 待开始的计划在第一次练习时由后端自动转为进行中；其他状态打开计划详情。首页与学习计划列表共用。
 */
/** 开始某个计划今天的练习（计划卡「开始 / 继续学习」与 AI 老师共用；规则见上） */
export async function startPlanPractice(
  plan: StudyPlanWithProgress | undefined,
  planId: number,
  onNavigate: NavigateFn | undefined,
  toast: ReturnType<typeof useToast>,
  returnTo: PassagePracticeReturn = 'plan-detail'
) {
  if (!plan || (plan.unified_status !== 'Pending' && plan.unified_status !== 'Active')) {
    onNavigate?.('plan-detail', { planId });
    return;
  }
  // 开始日在以后（D78）：不悄悄改成今天开始；想提前就在计划详情里点「提前开始」
  if (plan.unified_status === 'Pending' && plan.start_date && plan.start_date > localToday()) {
    toast.showInfo(`这个计划 ${formatDate(plan.start_date)} 开始`, '想提前开始，在计划详情里点「提前开始」');
    onNavigate?.('plan-detail', { planId });
    return;
  }
  const [schedules, passages] = await Promise.all([
    calendarService.getTodayStudySchedules(),
    passageService.getTodayPassageTasks(),
  ]);
  const todaySchedule = schedules.success ? schedules.data.find((t) => t.plan_id === planId) : undefined;
  const step = nextStepOf(plan.practice_content, todaySchedule, passages.success ? passages.data.filter((t) => t.planId === planId) : []);
  // 今天（或落下的那天）的单词还没练完：进单词拼读（回归 BUG02：漏了这一支，落到「今天都做完了」）
  if (step.kind === 'words' && todaySchedule) {
    onNavigate?.('word-practice', { planId, scheduleId: todaySchedule.schedule_id, returnTo });
    return;
  }
  if (step.kind === 'passage') {
    goTodayStep(step, planId, onNavigate, returnTo);
    return;
  }
  if (plan.practice_content === 'passages') {
    onNavigate?.('plan-detail', { planId });
    return;
  }
  // 今天的都做完了：不悄悄开一次「再练」或「提前练」，到计划详情看（那里有明确的「再练一次」）
  if (plan.unified_status === 'Active') {
    toast.showInfo('今天的练习都做完了', '想再练可以在计划详情里点「再练一次」');
    onNavigate?.('plan-detail', { planId });
    return;
  }
  // 待开始的计划：今天还没有日程（开始日在以后）时从第一天开始
  const result = await studyService.getStudyPlanSchedules(planId);
  if (!result.success) {
    toast.showError('无法开始练习', result.error);
    return;
  }
  const target = pickPracticeSchedule(result.data);
  if (target) {
    onNavigate?.('word-practice', { planId, scheduleId: target.id, returnTo });
  } else {
    toast.showInfo('日程都已练完', '可以在计划详情里再练一次');
    onNavigate?.('plan-detail', { planId });
  }
}

/** 今天这个计划接下来做什么（一天的练习连着做，D74）：下一项与还剩几项（含下一项）；都做完了 step 为 null */
export interface TodayNextStep {
  step: { kind: 'words'; scheduleId: number } | { kind: 'passage'; task: TodayPassageTask } | null;
  remaining: number;
}

/** 查今天的下一项（只看今天该做的：单词日程没练完 → 单词拼读；之后是到期的短文练习） */
export async function todayNextStep(planId: number, practiceContent?: PracticeContent): Promise<TodayNextStep> {
  const [schedules, passages] = await Promise.all([calendarService.getTodayStudySchedules(), passageService.getTodayPassageTasks()]);
  const schedule = schedules.success ? schedules.data.find((t) => t.plan_id === planId) : undefined;
  const tasks = passages.success ? passages.data.filter((t) => t.planId === planId) : [];
  const step = nextStepOf(practiceContent, schedule, tasks);
  const wordsLeft = practiceContent !== 'passages' && schedule && schedule.status !== 'completed' ? 1 : 0;
  const remaining = wordsLeft + tasks.filter((t) => t.status !== 'completed' && !t.awaitingSet).length;
  if (step.kind === 'words' && schedule) return { step: { kind: 'words', scheduleId: schedule.schedule_id }, remaining };
  if (step.kind === 'passage') return { step: { kind: 'passage', task: step.task }, remaining };
  return { step: null, remaining: 0 };
}

/** 下一项的名字：「单词拼读」「阅读理解《…》」「朗读《…》」 */
export function todayStepLabel(step: NonNullable<TodayNextStep['step']>): string {
  if (step.kind === 'words') return '单词拼读';
  const t = step.task;
  return `${practiceKindLabel(t.mode, t.setId)}《${t.title}》`;
}

/** 进入今天的下一项（单词拼读 / 短文练习 / 朗读） */
export function goTodayStep(step: NonNullable<TodayNextStep['step']>, planId: number, onNavigate: NavigateFn | undefined, returnTo: PassagePracticeReturn) {
  if (step.kind === 'words') return onNavigate?.('word-practice', { planId, scheduleId: step.scheduleId, returnTo });
  const t = step.task;
  if (t.setId !== null) onNavigate?.('passage-practice', { setId: t.setId, mode: t.mode, planId, returnTo });
  else onNavigate?.('passage-detail', { passageId: t.passageId, fromPlan: { planId, planName: t.planName }, returnTo });
}

export function usePlanPractice(
  plans: StudyPlanWithProgress[] | null | undefined,
  onNavigate?: NavigateFn,
  /** 练完 / 退出回到哪里（单词拼读、短文练习、朗读页都按它返回） */
  returnTo: PassagePracticeReturn = 'plan-detail'
) {
  const toast = useToast();

  return useCallback(
    (planId: number) => startPlanPractice(plans?.find((p) => p.id === planId), planId, onNavigate, toast, returnTo),
    [plans, onNavigate, toast, returnTo]
  );
}
