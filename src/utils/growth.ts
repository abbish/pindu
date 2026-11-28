import type { GrowthWeek, LearningGrowth } from '../types/study';
import { addLocalDays, parseLocalDate } from './datetime.ts';

/** 周柱状图可以切换看的两项（学习时长在前，默认看它） */
export type GrowthMetric = 'time' | 'known';

export const GROWTH_METRIC_LABEL: Record<GrowthMetric, string> = {
  time: '学习时长',
  known: '词汇量',
};

/** 一周的柱子：累计高度与这周新增 */
export interface WeekBar {
  start: string;
  total: number;
  added: number;
}

/** 周柱子：从第一次有累计的那周画起（前面全空的周不画），至少画 `minWeeks` 周 */
export function weekBars(weeks: GrowthWeek[], metric: GrowthMetric, minWeeks = 6): WeekBar[] {
  const firstUsed = weeks.findIndex((w) => w.knownTotal + w.wordsReadTotal + w.activeMsTotal > 0);
  const from = Math.min(firstUsed < 0 ? weeks.length : firstUsed, Math.max(0, weeks.length - minWeeks));
  return weeks.slice(from).map((w) =>
    metric === 'known' ? { start: w.start, total: w.knownTotal, added: w.knownNew } : { start: w.start, total: w.activeMsTotal, added: w.activeMsNew },
  );
}

const MINUTE = 60_000;
/** 纵轴每格可选的步长：时长（分钟）、词数 */
const TIME_STEPS = [10, 15, 20, 30, 60, 90, 120, 180, 300, 600, 900, 1200, 1800, 3000, 6000];
const COUNT_STEPS = [10, 20, 25, 50, 100, 200, 250, 500, 1000, 2000, 2500, 5000, 10000, 20000];

/**
 * 纵轴刻度：0 与三格，取能放下最大值的最小「好看」步长。
 * 有下限（时长 30 分钟、词数 30 个），学得少时柱子不会一下顶满。
 */
export function axisTicks(metric: GrowthMetric, max: number): number[] {
  const unit = metric === 'time' ? MINUTE : 1;
  const steps = metric === 'time' ? TIME_STEPS : COUNT_STEPS;
  const need = Math.max(0, max) / unit / 3;
  let step = steps.find((s) => s >= need);
  if (step === undefined) {
    const top = steps[steps.length - 1];
    step = Math.ceil(need / top) * top;
  }
  return [0, 1, 2, 3].map((i) => i * step * unit);
}

/** 纵轴刻度文字：短写（「30 分钟」「1.5 小时」「200」） */
export function axisLabel(metric: GrowthMetric, value: number): string {
  if (value === 0) return '0';
  return metricValue(metric, value);
}

/** 柱子上的数：词数加千分位，时长换成「3.5 小时」「40 分钟」 */
export function metricValue(metric: GrowthMetric, value: number): string {
  if (metric !== 'time') return value.toLocaleString('zh-CN');
  return hoursText(value);
}

/** 累计学习时长：不到 1 小时写分钟，以后写小时（一位小数，整数时不带小数） */
export function hoursText(ms: number): string {
  const seconds = Math.floor(Math.max(0, ms) / 1000);
  if (seconds < 60) return `${seconds} 秒`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes} 分钟`;
  const hours = Math.round((minutes / 60) * 10) / 10;
  return `${Number.isInteger(hours) ? hours : hours.toFixed(1)} 小时`;
}

/** 周一日期写成「11/23」 */
export function weekLabel(start: string): string {
  const [, m, d] = start.split('-');
  return `${Number(m)}/${Number(d)}`;
}

/** 下一个里程碑与进度（0–1）：从上一个已达到的算起 */
export function nextMilestone(g: Pick<LearningGrowth, 'known' | 'milestones'>): { target: number; left: number; progress: number } | null {
  const next = g.milestones.find((m) => m.reachedDate === null);
  if (!next) return null;
  const reached = g.milestones.filter((m) => m.reachedDate !== null);
  const from = reached.length > 0 ? reached[reached.length - 1].count : 0;
  return {
    target: next.count,
    left: next.count - g.known,
    progress: Math.min(1, Math.max(0, (g.known - from) / (next.count - from))),
  };
}

/** 本周一到周日的七天（本地日期），用于本周目标的七格 */
export function weekDays(today: string): string[] {
  const date = parseLocalDate(today);
  const offset = date ? (date.getDay() + 6) % 7 : 0;
  return Array.from({ length: 7 }, (_, i) => addLocalDays(today, i - offset));
}
