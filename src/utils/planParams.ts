/**
 * 学习计划参数（自适应间隔复习，D20；练习方法与计划天数见 planMethod.ts，D72 / D77）。
 * 每天新词数由计划天数算出；这里是估算时长、标准练法的复习尾巴等纯函数。
 * 与后端 `services/study_planning.rs`、`services/srs.rs` 的规则保持一致。
 */
import { addLocalDays } from './datetime.ts';

/** 每天新词数选项 */
export const DAILY_NEW_WORDS_OPTIONS: { value: number; label: string }[] = [
  { value: 3, label: '3 个' },
  { value: 5, label: '5 个' },
  { value: 8, label: '8 个' },
  { value: 10, label: '10 个' },
  { value: 15, label: '15 个' },
  { value: 20, label: '20 个' },
  { value: 30, label: '30 个' },
];

export const DEFAULT_DAILY_NEW_WORDS = 10;

/** 巩固期：最后一批词按 1 → 3 → 7 天复习三次升到“掌握”需要的天数（后端 CONSOLIDATION_DAYS） */
export const CONSOLIDATION_DAYS = 11;

/** 标准练法（D72）：整个周期由用户定，最后几天只复习（后端 `standard_review_tail`） */
export function standardReviewTail(totalDays: number): number {
  if (totalDays <= 3) return 0;
  return Math.min(7, Math.max(1, Math.round(totalDays * 0.2)));
}

/** 标准练法可选的天数（后端 STANDARD_DAYS_RANGE） */
export const STANDARD_DAYS_MIN = 1;
export const STANDARD_DAYS_MAX = 365;

/** 估算时长（分钟 / 词），按练习方法：长期记忆新词完整走三步、复习默写；标准简单的词一步就过、早期复习认读；突击不复习 */
const MINUTES: Record<'sprint' | 'standard' | 'thorough', { newWord: number; review: number }> = {
  thorough: { newWord: 1.5, review: 0.4 },
  standard: { newWord: 0.9, review: 0.25 },
  sprint: { newWord: 0.9, review: 0 },
};

export interface PlanEstimate {
  /** 学新词的天数 */
  learningDays: number;
  /** 计划总天数（学新词 + 巩固期） */
  periodDays: number;
  /** 结束日期 YYYY-MM-DD（start 为空时为空串） */
  endDate: string;
  /** 学新词期间每天大约的练习分钟数（新词 + 稳定后的复习量） */
  minutesPerDay: number;
}

/** 生成规划前的预估（实际以后端规划结果为准） */
export function estimatePlan(totalWords: number, dailyNewWords: number, startDate: string, mode: 'sprint' | 'standard' | 'thorough' = 'thorough'): PlanEstimate {
  const daily = Math.max(1, dailyNewWords);
  const learningDays = Math.max(1, Math.ceil(Math.max(0, totalWords) / daily));
  const periodDays = learningDays + CONSOLIDATION_DAYS;
  // 稳定期每天到期的复习约为每天新词数的 2 倍（1、3、7 天三个间隔叠加后的平均量）
  const m = MINUTES[mode];
  const minutesPerDay = Math.round(daily * m.newWord + daily * 2 * m.review);
  return {
    learningDays,
    periodDays,
    endDate: startDate ? addLocalDays(startDate, periodDays - 1) : '',
    minutesPerDay,
  };
}
