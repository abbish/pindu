import type { Badge } from '../types/study';
import { hoursText } from './growth.ts';

/** 学到东西了（练习做完、读完一篇）：徽章庆祝与首页成长会重新读 */
export const GROWTH_CHANGED_EVENT = 'pindu:growth-changed';

export function notifyGrowthChanged(): void {
  window.dispatchEvent(new Event(GROWTH_CHANGED_EVENT));
}

/** 各级的名字（1–5 级） */
export const LEVEL_NAMES = ['青铜', '白银', '黄金', '铂金', '钻石'] as const;

/** 第 level 级的名字；0 级是「还没点亮」 */
export const levelName = (level: number): string => (level >= 1 ? LEVEL_NAMES[Math.min(level, LEVEL_NAMES.length) - 1] : '还没点亮');

/** 数量写法：学习时长写成小时 / 分钟，其它加千分位与量词 */
export function badgeAmount(b: Pick<Badge, 'id' | 'unit'>, n: number): string {
  if (b.id === 'time') return hoursText(n);
  return `${Math.max(0, n).toLocaleString('zh-CN')} ${b.unit}`;
}

/** 下一级的门槛；满级为 null */
export const nextTarget = (b: Pick<Badge, 'level' | 'targets'>): number | null => b.targets[b.level] ?? null;

/** 到下一级的进度 0–1：从这一级的门槛算起；满级为 1 */
export function levelProgress(b: Pick<Badge, 'level' | 'targets' | 'current'>): number {
  const next = nextTarget(b);
  if (next === null) return 1;
  const from = b.level > 0 ? b.targets[b.level - 1] : 0;
  return Math.min(1, Math.max(0, (b.current - from) / Math.max(1, next - from)));
}

/** 下一级还差多少：「再读 3 篇升白银」用的「3 篇」；满级为 null */
export function levelLeft(b: Pick<Badge, 'id' | 'unit' | 'level' | 'targets' | 'current'>): string | null {
  const next = nextTarget(b);
  if (next === null) return null;
  const left = next - b.current;
  // 时长不足 1 分钟也说「1 分钟」，不说「30 秒」
  if (b.id === 'time') return hoursText(Math.max(60_000, Math.ceil(left / 60_000) * 60_000));
  return badgeAmount(b, left);
}

/** 庆祝与首页排在前面的：升了级没看过的在前，其余保持目录顺序 */
export function newFirst(badges: Badge[]): Badge[] {
  return [...badges.filter((b) => b.isNew), ...badges.filter((b) => !b.isNew)];
}
