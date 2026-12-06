/**
 * 学习热力图网格（纯函数，有 node 测试）。
 * 列 = 周（周一开头），行 = 周一…周日；最后一列包含今天，今天之后的格子标记为 future。
 * 学过的日子与首页学习成长同一口径（计划、自由做题、模拟考试、对话练习都算），颜色深浅按当天的学习时长。
 */
import { toLocalDateKey } from './datetime.ts';

export { toLocalDateKey };

export interface HeatmapActivity {
  /** 本地日期 YYYY-MM-DD */
  date: string;
  /** 学习时长（毫秒） */
  active_ms?: number;
  practiced_words: number;
  mastered_words: number;
  /** 做完的题组与读完的短文 */
  passages?: number;
  /** 交卷的模拟考试 */
  exams?: number;
  /** 对话练习 */
  dialogues?: number;
}

export interface HeatmapCell {
  /** 本地日期 YYYY-MM-DD */
  date: string;
  /** 学习时长（毫秒） */
  activeMs: number;
  practiced: number;
  mastered: number;
  passages: number;
  exams: number;
  dialogues: number;
  /** 0 = 无学习，1–4 = 由浅到深 */
  level: 0 | 1 | 2 | 3 | 4;
  isToday: boolean;
  /** 今天之后（最后一周的剩余天数），不显示 */
  future: boolean;
}

export interface HeatmapGrid {
  /** weeks[列][行]，行 0 = 周一 */
  weeks: HeatmapCell[][];
  /** 月份标签：在该月第一次出现的列上显示 */
  monthLabels: { column: number; label: string }[];
  /** 区间内（不含 future）有学习的天数与学习时长合计（毫秒） */
  activeDays: number;
  totalMs: number;
}

type DayAmount = Pick<HeatmapCell, 'activeMs' | 'practiced' | 'mastered' | 'passages' | 'exams' | 'dialogues'>;

/** 颜色深浅的学习量：学习时长；学过但没记下时长的（如只朗读没计时）至少算最浅一级 */
const amount = (d: DayAmount) =>
  d.activeMs > 0 ? d.activeMs : d.practiced + d.mastered + d.passages + d.exams + d.dialogues > 0 ? 1 : 0;

/** 学习时长的说法：不到一小时写分钟（不到一分钟算 1 分钟），否则写几小时几分 */
export function studyTimeText(ms: number): string {
  if (ms <= 0) return '0 分钟';
  const minutes = Math.max(1, Math.round(ms / 60000));
  if (minutes < 60) return `${minutes} 分钟`;
  const h = Math.floor(minutes / 60);
  const m = minutes % 60;
  return m > 0 ? `${h} 小时 ${m} 分钟` : `${h} 小时`;
}

/** 按区间最大值四等分映射到 1–4 级；0 为无学习 */
export function heatLevel(count: number, max: number): HeatmapCell['level'] {
  if (count <= 0 || max <= 0) return 0;
  const level = Math.ceil((count / max) * 4);
  return Math.min(4, Math.max(1, level)) as HeatmapCell['level'];
}

/** 构建 `weekCount` 周的网格，最后一列为今天所在周 */
export function buildHeatmap(activity: HeatmapActivity[], today: Date, weekCount: number): HeatmapGrid {
  const byDate = new Map(activity.map((a) => [a.date, a]));
  const todayKey = toLocalDateKey(today);
  const mondayOffset = (today.getDay() + 6) % 7; // 周一 = 0
  const start = new Date(today.getFullYear(), today.getMonth(), today.getDate() - mondayOffset - (weekCount - 1) * 7);

  const days: Omit<HeatmapCell, 'level'>[] = [];
  for (let i = 0; i < weekCount * 7; i++) {
    const d = new Date(start.getFullYear(), start.getMonth(), start.getDate() + i);
    const key = toLocalDateKey(d);
    const a = byDate.get(key);
    days.push({
      date: key,
      activeMs: a?.active_ms ?? 0,
      practiced: a?.practiced_words ?? 0,
      mastered: a?.mastered_words ?? 0,
      passages: a?.passages ?? 0,
      exams: a?.exams ?? 0,
      dialogues: a?.dialogues ?? 0,
      isToday: key === todayKey,
      future: key > todayKey,
    });
  }

  const visible = days.filter((d) => !d.future);
  const max = Math.max(0, ...visible.map(amount));
  const weeks: HeatmapCell[][] = [];
  const monthLabels: HeatmapGrid['monthLabels'] = [];
  let lastMonth = -1;
  for (let w = 0; w < weekCount; w++) {
    const column = days.slice(w * 7, w * 7 + 7).map((d) => ({ ...d, level: d.future ? 0 : heatLevel(amount(d), max) }) as HeatmapCell);
    weeks.push(column);
    const month = Number(column[0].date.slice(5, 7));
    if (month !== lastMonth) {
      monthLabels.push({ column: w, label: `${month}月` });
      lastMonth = month;
    }
  }

  return {
    weeks,
    monthLabels,
    activeDays: visible.filter((d) => amount(d) > 0).length,
    totalMs: visible.reduce((s, d) => s + d.activeMs, 0),
  };
}
