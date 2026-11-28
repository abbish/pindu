import React, { useState } from 'react';
import { CalendarCheck, Check, Clock, Sparkles, Star, TrendingUp } from 'lucide-react';
import { Card } from '@/components/ui/card';
import { Skeleton } from '@/components/ui/skeleton';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';
import { cn } from '@/lib/utils';
import { useToday } from '@/hooks/useToday';
import { MODE_TAB_TITLE } from '@/utils/passage';
import {
  axisLabel,
  axisTicks,
  GROWTH_METRIC_LABEL,
  hoursText,
  metricValue,
  nextMilestone,
  weekBars,
  weekDays,
  weekLabel,
  type GrowthMetric,
} from '@/utils/growth';
import type { NavigateFn } from '@/navigation';
import { TeacherNote } from './TeacherNote';
import type { GrowthHighlight, LearningGrowth } from '@/types/study';

const fmt = (n: number) => n.toLocaleString('zh-CN');
/** 每周目标：学满 10 分钟的天数（与后端 growth::GOAL_DAYS_PER_WEEK 一致） */
const WEEK_GOAL_DAYS = 3;

/**
 * 周柱状图：柱高是到这周为止的累计，顶上深色一段是那周新增。
 * 纵轴有下限与刻度（学得少时不会一根顶满），本周柱子上标出累计值；还没学的周只留底线上的一小段。
 */
const WeekChart: React.FC<{ growth: LearningGrowth }> = ({ growth }) => {
  const [metric, setMetric] = useState<GrowthMetric>('time');
  const bars = weekBars(growth.weeks, metric);
  const ticks = axisTicks(metric, Math.max(0, ...bars.map((b) => b.total)));
  const top = ticks[ticks.length - 1];
  const thisWeek = bars[bars.length - 1];
  const pct = (v: number) => `${(v / top) * 100}%`;
  return (
    <div className="flex min-w-0 flex-col gap-4">
      <div className="flex items-center justify-between gap-2">
        <div className="text-sm">
          <span className="font-medium">每周累计</span>
          <span className="ml-2 text-muted-foreground">
            这周 <span className="font-medium text-primary tabular-nums">+{metricValue(metric, thisWeek?.added ?? 0)}</span>
          </span>
        </div>
        <ToggleGroup
          type="single"
          value={metric}
          onValueChange={(v) => v && setMetric(v as GrowthMetric)}
          className="rounded-lg bg-background/60 p-0.5"
          aria-label="看哪一项"
        >
          {(Object.keys(GROWTH_METRIC_LABEL) as GrowthMetric[]).map((m) => (
            <ToggleGroupItem key={m} value={m} className="h-7 rounded-md px-3 text-xs data-[state=on]:bg-background data-[state=on]:shadow-sm">
              {GROWTH_METRIC_LABEL[m]}
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
      </div>
      <div className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-2">
        {/* 纵轴刻度 */}
        <div className="relative h-40 text-[11px] text-muted-foreground tabular-nums">
          {ticks.map((t) => (
            <span key={t} className="invisible block h-0 leading-none whitespace-nowrap">
              {axisLabel(metric, t)}
            </span>
          ))}
          {ticks.map((t) => (
            <span key={t} className="absolute right-0 translate-y-1/2 leading-none whitespace-nowrap" style={{ bottom: pct(t) }}>
              {axisLabel(metric, t)}
            </span>
          ))}
        </div>
        {/* 绘图区：网格线 + 柱子 */}
        <div className="relative h-40">
          {ticks.map((t) => (
            <div key={t} className={cn('absolute inset-x-0 border-t', t === 0 ? 'border-foreground/20' : 'border-dashed border-foreground/10')} style={{ bottom: pct(t) }} />
          ))}
          <div
            className="relative flex h-full items-end gap-2"
            role="img"
            aria-label={`最近 ${bars.length} 周${GROWTH_METRIC_LABEL[metric]}的累计：${bars.map((b) => metricValue(metric, b.total)).join('、')}`}
          >
            {bars.map((b, i) => {
              const last = i === bars.length - 1;
              const before = b.total - b.added;
              return (
                <Tooltip key={b.start}>
                  <TooltipTrigger asChild>
                    <div className="group flex h-full min-w-0 flex-1 cursor-default flex-col items-center justify-end">
                      {b.total > 0 ? (
                        <div className="relative flex w-full max-w-7 flex-col justify-end gap-0.5" style={{ height: pct(b.total), minHeight: 6 }}>
                          {last && (
                            <span className="absolute bottom-full left-1/2 mb-1 -translate-x-1/2 text-xs font-medium whitespace-nowrap tabular-nums">
                              {metricValue(metric, b.total)}
                            </span>
                          )}
                          {b.added > 0 && (
                            <div
                              className={cn('w-full rounded-t-sm transition-opacity group-hover:opacity-80', last ? 'bg-chart-1' : 'bg-chart-1/70', before <= 0 && 'flex-1')}
                              style={before > 0 ? { height: `${(b.added / b.total) * 100}%`, minHeight: 3 } : undefined}
                            />
                          )}
                          {before > 0 && <div className={cn('w-full flex-1 bg-chart-1/30 transition-opacity group-hover:opacity-80', b.added <= 0 && 'rounded-t-sm')} />}
                        </div>
                      ) : (
                        <div className="h-0.5 w-full max-w-7 rounded-full bg-foreground/15" />
                      )}
                    </div>
                  </TooltipTrigger>
                  <TooltipContent>
                    {last ? '本周' : `${weekLabel(b.start)} 那周`}：+{metricValue(metric, b.added)}，累计 {metricValue(metric, b.total)}
                  </TooltipContent>
                </Tooltip>
              );
            })}
          </div>
        </div>
        {/* 横轴：每周一的日期 */}
        <div />
        <div className="mt-1.5 flex gap-2 text-[11px] text-muted-foreground">
          {bars.map((b, i) => {
            const fromEnd = bars.length - 1 - i;
            return (
              <div key={b.start} className={cn('min-w-0 flex-1 text-center whitespace-nowrap tabular-nums', fromEnd === 0 && 'font-medium text-foreground')}>
                {fromEnd === 0 ? '本周' : bars.length > 8 && fromEnd % 2 === 1 ? '' : weekLabel(b.start)}
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
};

/** 顶部大卡：我认识多少个词（最显眼）与下一站；右边每周累计的柱状图（学习时长 / 词汇量） */
const GrowthHero: React.FC<{ growth: LearningGrowth }> = ({ growth }) => {
  const next = nextMilestone(growth);
  return (
    <Card className="grid grid-cols-[minmax(0,1fr)_minmax(0,1.3fr)] gap-8 border-primary/15 bg-linear-to-br from-accent via-card to-card px-7 py-6 max-md:grid-cols-1">
      <div className="flex min-w-0 flex-col">
        <div className="text-sm font-medium text-primary">我认识</div>
        <div className="mt-1 flex items-baseline gap-2">
          <span className="text-7xl leading-none font-semibold tracking-tight text-primary tabular-nums">{fmt(growth.known)}</span>
          <span className="text-lg text-foreground">个英语单词</span>
        </div>
        <div className="mt-2 flex items-center gap-1.5 text-sm text-muted-foreground">
          {growth.knownThisWeek > 0 ? (
            <>
              <TrendingUp className="size-4 text-primary" />
              这周新认识 <span className="font-medium text-foreground">+{growth.knownThisWeek}</span> 个
            </>
          ) : (
            '这周做一次练习，词汇量就会往上涨'
          )}
        </div>

        {next && (
          <div className="mt-5">
            <div className="flex justify-between text-sm">
              <span>
                下一站：<span className="font-medium">{fmt(next.target)} 个词</span>
              </span>
              <span className="text-muted-foreground">还差 {fmt(next.left)} 个</span>
            </div>
            <div className="mt-1.5 h-2 overflow-hidden rounded-full bg-primary/10">
              <div className="h-full rounded-full bg-chart-1 transition-all" style={{ width: `${next.progress * 100}%` }} />
            </div>
          </div>
        )}
      </div>
      <WeekChart growth={growth} />
    </Card>
  );
};

/** 每周目标：这周学满 10 分钟的天数（3 天达标）+ 本周七格；达标的周数算进「好习惯」徽章 */
const WeekGoalCard: React.FC<{ growth: LearningGrowth }> = ({ growth }) => {
  const today = useToday();
  const studied = new Set(growth.weekStudyDates);
  const full = new Set(growth.weekGoalDates);
  const done = Math.min(full.size, WEEK_GOAL_DAYS);
  const reached = full.size >= WEEK_GOAL_DAYS;
  const left = WEEK_GOAL_DAYS - done;
  const hint = reached
    ? `这周达标了，一共 ${growth.goalWeeks} 周达标`
    : full.has(today)
      ? `今天学满了，这周再学满 ${left} 天就达标`
      : studied.has(today)
        ? '今天再学一会儿，满 10 分钟就算一天'
        : `今天学满 10 分钟，这周还差 ${left} 天达标`;
  return (
    <Card className="gap-3 px-5 py-4">
      <div className="flex items-center gap-2">
        <CalendarCheck className="size-5 text-chart-3" />
        <span className="font-medium">本周目标</span>
        <span className="text-sm text-muted-foreground tabular-nums">
          {done} / {WEEK_GOAL_DAYS} 天
        </span>
        {reached && <span className="ml-auto rounded-full bg-chart-3/15 px-2 py-0.5 text-xs text-chart-3">达标了</span>}
      </div>
      <div className="grid grid-cols-7 gap-1.5 text-center text-xs text-muted-foreground">
        {weekDays(today).map((d, i) => {
          const isFull = full.has(d);
          const some = !isFull && studied.has(d);
          const isToday = d === today;
          return (
            <div key={d} className="flex flex-col items-center gap-1">
              <span className={cn(isToday && 'font-medium text-foreground')}>{isToday ? '今天' : '一二三四五六日'[i]}</span>
              <span
                title={isFull ? '学满 10 分钟' : some ? '学了，还不到 10 分钟' : undefined}
                className={cn(
                  'flex size-7 items-center justify-center rounded-full',
                  isFull ? 'bg-primary text-primary-foreground' : some ? 'bg-primary/25 text-primary' : isToday ? 'border-2 border-dashed border-primary/60' : 'bg-muted',
                )}
              >
                {(isFull || some) && <Check className="size-4" />}
              </span>
            </div>
          );
        })}
      </div>
      <div className="text-xs text-muted-foreground">{hint}</div>
    </Card>
  );
};

/** 累计成果：学习时长、学了几天、读过的英文、读完几篇 */
const TotalsCard: React.FC<{ growth: LearningGrowth }> = ({ growth }) => (
  <Card className="gap-3 px-5 py-4">
    <div className="flex items-center gap-2">
      <Clock className="size-5 text-primary" />
      <span className="text-3xl font-semibold tabular-nums">{hoursText(growth.totalActiveMs)}</span>
      <span className="text-sm text-muted-foreground">认真学习</span>
    </div>
    <div className="grid grid-cols-3 gap-2 text-sm">
      <Total value={fmt(growth.studyDays)} unit="天" label="学过的日子" />
      <Total value={fmt(growth.wordsRead)} unit="个" label="读过的英文单词" />
      <Total value={fmt(growth.passagesRead)} unit="篇" label="读完的短文" />
    </div>
  </Card>
);

const Total: React.FC<{ value: string; unit: string; label: string }> = ({ value, unit, label }) => (
  <div className="min-w-0">
    <div>
      <span className="text-lg font-semibold tabular-nums">{value}</span>
      <span className="ml-0.5 text-xs text-muted-foreground">{unit}</span>
    </div>
    <div className="truncate text-xs text-muted-foreground">{label}</div>
  </div>
);

/** 进步之星：成绩变高的题组、曾经写错现在会写的词 */
const HighlightsCard: React.FC<{ highlights: GrowthHighlight[]; onNavigate?: NavigateFn }> = ({ highlights, onNavigate }) => {
  const open = (h: GrowthHighlight) => {
    if (h.wordBookId) onNavigate?.('wordbook-detail', { id: h.wordBookId, tab: 'vocab' });
    else if (h.passageId) onNavigate?.('passage-detail', { passageId: h.passageId, tab: 'sets' });
  };
  return (
    <Card className="gap-3 px-5 py-4">
      <div className="flex items-center gap-2 font-medium">
        <Star className="size-5 text-chart-3" />
        进步之星
      </div>
      {highlights.length === 0 ? (
        <div className="text-sm text-muted-foreground">同一套题多做几次，成绩变高了就会出现在这里</div>
      ) : (
        <div className="flex flex-col gap-2.5">
          {highlights.map((h, i) =>
            h.kind === 'set_improved' ? (
              <button key={i} type="button" onClick={() => open(h)} className="-mx-2 rounded-md px-2 py-1 text-left hover:bg-muted">
                <div className="truncate text-xs text-muted-foreground">
                  {h.title} · {h.mode ? MODE_TAB_TITLE[h.mode] : ''}
                </div>
                <div className="flex items-baseline gap-1.5 tabular-nums">
                  <span className="text-lg font-semibold">{Math.round(h.fromPercent ?? 0)}%</span>
                  <TrendingUp className="size-4 self-center text-primary" />
                  <span className="text-lg font-semibold text-primary">{Math.round(h.toPercent ?? 0)}%</span>
                </div>
              </button>
            ) : (
              <div key={i} className="py-1">
                <div className="text-xs text-muted-foreground">曾经写错的词</div>
                <div>
                  <span className="text-lg font-semibold tabular-nums">{h.count}</span> 个现在都会写了
                </div>
              </div>
            ),
          )}
        </div>
      )}
    </Card>
  );
};

export interface GrowthOverviewProps {
  growth: LearningGrowth | null;
  loading?: boolean;
  onNavigate?: NavigateFn;
}

/**
 * 首页的学习成长（D87）：只会往上走的累计成果，给孩子看得见的成就感。
 * 大卡突出「我认识多少个词」与每周累计的柱状图；下面一排是本周目标、累计学习、AI 老师的观察（没配 AI 时是规则算的进步之星）。
 */
export const GrowthOverview: React.FC<GrowthOverviewProps> = ({ growth, loading, onNavigate }) => {
  if (loading && !growth) {
    return (
      <div className="flex flex-col gap-3">
        <Skeleton className="h-72 rounded-xl" />
        <div className="grid grid-cols-3 gap-3">
          {[0, 1, 2].map((i) => (
            <Skeleton key={i} className="h-36 rounded-xl" />
          ))}
        </div>
      </div>
    );
  }
  if (!growth) return null;
  const fresh = growth.known === 0 && growth.passagesRead === 0 && growth.totalActiveMs === 0;
  return (
    <div className="flex flex-col gap-3">
      {fresh ? (
        <Card className="flex-row items-center gap-4 border-primary/15 bg-linear-to-br from-accent via-card to-card px-7 py-6">
          <Sparkles className="size-8 shrink-0 text-primary" />
          <div>
            <div className="text-lg font-semibold">从第一个词开始</div>
            <div className="text-sm text-muted-foreground">做完一次练习，这里会记下你认识的每一个词、读过的每一篇短文。</div>
          </div>
        </Card>
      ) : (
        <GrowthHero growth={growth} />
      )}
      <div className="grid grid-cols-3 gap-3 max-md:grid-cols-1">
        <WeekGoalCard growth={growth} />
        <TotalsCard growth={growth} />
        <TeacherNote onNavigate={onNavigate} fallback={<HighlightsCard highlights={growth.highlights} onNavigate={onNavigate} />} />
      </div>
    </div>
  );
};

