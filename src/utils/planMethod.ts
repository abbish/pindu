/**
 * 学习计划的「练习方法 + 计划天数」（D72 / D77）：新建页、设置页、计划卡、详情页共用的选项与说明。
 * 规则与后端 `services/study_planning.rs`（build_period_schedule、standard_review_tail、THOROUGH_DAYS）一致。
 */
import { addLocalDays, formatDate, parseLocalDate } from './datetime.ts';
import { standardReviewTail } from './planParams.ts';
import type { PracticeMode } from '../types/study.ts';

/** 练习方法：名字与一句说明 */
export const PRACTICE_METHODS: { value: PracticeMode; label: string; hint: string }[] = [
  { value: 'standard', label: '标准（推荐）', hint: '在你选的日期里学完，简单的词一次写对就过，复习以认读为主' },
  { value: 'sprint', label: '突击', hint: '一天学完全部，不安排复习，适合考前' },
  { value: 'thorough', label: '长期记忆', hint: '按记忆曲线反复复习，每个词完整练、复习都默写，直到记牢' },
];

export const methodHint = (mode: PracticeMode) => PRACTICE_METHODS.find((m) => m.value === mode)?.hint ?? '';

/** 长期记忆：固定周期（最后 11 天按记忆曲线巩固） */
export const THOROUGH_DAYS = [
  { days: 21, label: '3 周' },
  { days: 30, label: '1 个月' },
  { days: 60, label: '2 个月' },
  { days: 90, label: '3 个月' },
];
/** 各方法默认的天数；标准默认两周 */
export const DEFAULT_DAYS: Record<PracticeMode, number> = { sprint: 1, standard: 14, thorough: 30 };
/** 长期记忆最后巩固的天数（后端 CONSOLIDATION_DAYS） */
export const THOROUGH_REVIEW_DAYS = 11;

/** 计划天数：记了就用；旧计划按起止日期算 */
export function planDays(plan: { study_period_days?: number | null; start_date?: string | null; end_date?: string | null }): number {
  if (plan.study_period_days && plan.study_period_days > 0) return plan.study_period_days;
  const start = parseLocalDate(plan.start_date);
  const end = parseLocalDate(plan.end_date);
  if (!start || !end) return 0;
  return Math.max(1, Math.round((end.getTime() - start.getTime()) / 86_400_000) + 1);
}

/** 天数怎么说：长期记忆说「1 个月」，突击说「3 天学完」，标准说「14 天」 */
export function daysText(mode: PracticeMode, days: number): string {
  if (mode === 'thorough') return THOROUGH_DAYS.find((o) => o.days === days)?.label ?? `${days} 天`;
  if (mode === 'sprint') return days <= 1 ? '一天学完' : `${days} 天学完`;
  return `${days} 天`;
}

/** 这个周期里最后只复习的天数：标准约两成，长期记忆 11 天，突击没有 */
export function reviewTail(mode: PracticeMode, days: number): number {
  if (mode === 'sprint') return 0;
  if (mode === 'thorough') return THOROUGH_REVIEW_DAYS;
  return standardReviewTail(days);
}

/** 两个日期之间共几天（含首尾；end 早于 start 时为 0） */
export function daysBetween(start: string, end: string): number {
  const s = parseLocalDate(start);
  const e = parseLocalDate(end);
  if (!s || !e) return 0;
  return Math.max(0, Math.round((e.getTime() - s.getTime()) / 86_400_000) + 1);
}

/** 从开始日算的结束日（YYYY-MM-DD） */
export const periodEnd = (start: string, days: number) => addLocalDays(start, Math.max(1, days) - 1);

/** 计划卡与详情头部的一句：「标准 · 14 天 · 到 10月31日」 */
export function methodLine(mode: PracticeMode, days: number, endDate?: string | null): string {
  const name = { standard: '标准', sprint: '突击', thorough: '长期记忆' }[mode];
  return [name, days > 0 ? daysText(mode, days) : null, endDate ? `到 ${formatDate(endDate)}` : null].filter(Boolean).join(' · ');
}

/** 做题与朗读怎么分：「每天 3 项」「每天一项」「每 2 天一项」 */
export function spreadText(perDay: number, interval: number): string {
  if (perDay > 1) return `每天 ${perDay} 项`;
  return interval <= 1 ? '每天一项' : `每 ${interval} 天一项`;
}

/** 「掌握」与计划什么时候完成，按练习方法说 */
export function masteryNote(mode: PracticeMode): string {
  if (mode === 'sprint') return '学过一遍就算掌握，全部学完计划就完成';
  if (mode === 'standard') return '复习时认对、写对就升级；到结束日计划完成';
  return '隔 7 天还能写对算已掌握，全部掌握后计划完成';
}

/** 一项练习叫什么（与新建页「练什么」一致）：阅读理解 / 听力理解 / 词汇理解；没有题组的是朗读 */
export function practiceKindLabel(mode: 'reading' | 'listening' | 'vocab', setId: number | null, awaiting = false): string {
  if (setId === null && !awaiting) return '朗读';
  return { reading: '阅读理解', listening: '听力理解', vocab: '词汇理解' }[mode];
}
