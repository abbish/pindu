/**
 * 计划列表的分组（D79，纯函数）：「在学」按今天要做什么分——创建中 → 今天要学 → 今天已学完 → 之后开始 → 今天没有安排 → 已暂停；
 * 「已结束」分已完成 / 已结束。规则与计划卡「今天」一行一致（utils/planToday.ts）。
 */
import type { TodayStudySchedule, UnifiedStudyPlanStatus } from '../types/study.ts';
import type { TodayPassageTask } from '../types/passage.ts';

export type PlanSection = 'preparing' | 'today' | 'doneToday' | 'upcoming' | 'idle' | 'paused' | 'draft' | 'completed' | 'terminated';

export const PLAN_SECTIONS: { key: PlanSection; label: string; ended: boolean }[] = [
  { key: 'preparing', label: '创建中', ended: false },
  { key: 'today', label: '今天要学', ended: false },
  { key: 'doneToday', label: '今天已学完', ended: false },
  { key: 'upcoming', label: '之后开始', ended: false },
  { key: 'idle', label: '今天没有安排', ended: false },
  { key: 'paused', label: '已暂停', ended: false },
  { key: 'draft', label: '草稿', ended: false },
  { key: 'completed', label: '已完成', ended: true },
  { key: 'terminated', label: '已结束', ended: true },
];

export interface PlanSectionInput {
  status: UnifiedStudyPlanStatus | string;
  startDate?: string | null;
  /** 正在「准备学习计划」 */
  preparing: boolean;
  /** 这个计划今天的单词日程（含落下待补的） */
  schedule?: TodayStudySchedule;
  /** 这个计划今天的做题与朗读（到期没完成的 + 今天完成的） */
  passages: TodayPassageTask[];
  /** 今天（本地日期 YYYY-MM-DD） */
  today: string;
}

export function sectionOf(p: PlanSectionInput): PlanSection {
  if (p.status === 'Completed') return 'completed';
  if (p.status === 'Terminated') return 'terminated';
  if (p.preparing) return 'preparing';
  if (p.status === 'Paused') return 'paused';
  if (p.status === 'Draft') return 'draft';
  if (p.startDate && p.startDate > p.today) return 'upcoming';
  const wordsLeft = !!p.schedule && p.schedule.status !== 'completed';
  const tasksLeft = p.passages.some((t) => t.status !== 'completed' && !t.awaitingSet);
  if (wordsLeft || tasksLeft) return 'today';
  // 只有在等出题的练习：今天还没有能做的，不算「已学完」
  const hadToday = !!p.schedule || p.passages.some((t) => !t.awaitingSet);
  return hadToday ? 'doneToday' : 'idle';
}
