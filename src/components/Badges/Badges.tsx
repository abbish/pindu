import React, { useCallback, useEffect, useRef, useState } from 'react';
import { Award, BookA, BookOpen, CalendarCheck, ChevronRight, Clock, MessagesSquare, Mic, Star, Trophy, type LucideIcon } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Card } from '@/components/ui/card';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';
import { cn } from '@/lib/utils';
import { studyService } from '@/services/studyService';
import { formatDate } from '@/utils/datetime';
import { badgeAmount, GROWTH_CHANGED_EVENT, levelLeft, levelName, levelProgress, newFirst } from '@/utils/badges';
import type { NavigateFn, PageKey } from '@/navigation';
import type { Badge, BadgeId, BadgeOverview } from '@/types/study';

/** 各徽章的图标与颜色（类名写全，Tailwind 才能生成） */
const STYLE: Record<BadgeId, { icon: LucideIcon; lit: string; bar: string }> = {
  habit: { icon: CalendarCheck, lit: 'bg-chart-3/15 text-chart-3 ring-chart-3/50', bar: 'bg-chart-3' },
  time: { icon: Clock, lit: 'bg-primary/15 text-primary ring-primary/50', bar: 'bg-primary' },
  vocab: { icon: BookA, lit: 'bg-chart-2/15 text-chart-2 ring-chart-2/50', bar: 'bg-chart-2' },
  reading: { icon: BookOpen, lit: 'bg-chart-1/15 text-chart-1 ring-chart-1/50', bar: 'bg-chart-1' },
  score: { icon: Trophy, lit: 'bg-chart-5/15 text-chart-5 ring-chart-5/50', bar: 'bg-chart-5' },
  speak: { icon: Mic, lit: 'bg-chart-4/15 text-chart-4 ring-chart-4/50', bar: 'bg-chart-4' },
  dialogue: { icon: MessagesSquare, lit: 'bg-success/15 text-success ring-success/50', bar: 'bg-success' },
};
const styleOf = (b: Badge) => STYLE[b.id] ?? STYLE.vocab;

/** 几颗星（到了几级） */
export const LevelStars: React.FC<{ level: number; total?: number; className?: string }> = ({ level, total = 5, className }) => (
  <span className={cn('inline-flex gap-0.5', className)} aria-label={`${level} 级`}>
    {Array.from({ length: total }, (_, i) => (
      <Star key={i} className={cn('size-3', i < level ? 'fill-chart-3 text-chart-3' : 'text-muted-foreground/30')} />
    ))}
  </span>
);

/** 徽章的圆形图标：点亮的是彩色，还没点亮的是虚线灰色 */
export const BadgeMedal: React.FC<{ badge: Badge; size?: 'md' | 'lg'; className?: string }> = ({ badge, size = 'md', className }) => {
  const style = styleOf(badge);
  const Icon = style.icon;
  return (
    <span
      className={cn(
        'relative flex shrink-0 items-center justify-center rounded-full',
        size === 'lg' ? 'size-20' : 'size-14',
        badge.level > 0 ? cn('ring-2', style.lit, badge.level >= 3 && 'ring-4') : 'border-2 border-dashed border-muted-foreground/30 text-muted-foreground/60',
        className,
      )}
    >
      <Icon className={size === 'lg' ? 'size-9' : 'size-6'} />
    </span>
  );
};

/** 到下一级的进度条 + 还差多少 */
const NextLevel: React.FC<{ badge: Badge; className?: string }> = ({ badge, className }) => {
  const left = levelLeft(badge);
  if (left === null) return <span className={cn('text-xs text-muted-foreground', className)}>已经满级</span>;
  return (
    <div className={cn('flex w-full flex-col items-center gap-1', className)}>
      <div className="h-1.5 w-full max-w-24 overflow-hidden rounded-full bg-muted">
        <div className={cn('h-full rounded-full', styleOf(badge).bar)} style={{ width: `${levelProgress(badge) * 100}%` }} />
      </div>
      <span className="text-[11px] text-muted-foreground tabular-nums">
        再 {left} 升{levelName(badge.level + 1)}
      </span>
    </div>
  );
};

/** 首页的一枚：图标、名字、几级、到下一级的进度 */
export const BadgeTile: React.FC<{ badge: Badge }> = ({ badge }) => (
  <Tooltip>
    <TooltipTrigger asChild>
      <div className="relative flex min-w-0 flex-col items-center gap-1.5 text-center">
        <BadgeMedal badge={badge} />
        {badge.isNew && <span className="absolute top-0 right-1/2 translate-x-8 rounded-full bg-primary px-1.5 text-[10px] leading-4 text-primary-foreground">新</span>}
        <div className="flex items-baseline gap-1 text-sm">
          <span className={cn(badge.level > 0 ? 'font-medium' : 'text-muted-foreground')}>{badge.name}</span>
          {badge.level > 0 && <span className="text-xs text-muted-foreground">{levelName(badge.level)}</span>}
        </div>
        <LevelStars level={badge.level} />
        <NextLevel badge={badge} />
      </div>
    </TooltipTrigger>
    <TooltipContent className="max-w-60">
      {badge.description}。现在 {badgeAmount(badge, badge.current)}
    </TooltipContent>
  </Tooltip>
);

/** 首页的徽章一排：七枚，各自几级、离下一级多远 */
export const BadgeShelf: React.FC<{ overview: BadgeOverview | null; onNavigate?: NavigateFn }> = ({ overview, onNavigate }) => {
  if (!overview) return null;
  return (
    <Card className="gap-4 px-5 py-4">
      <div className="flex items-center justify-between">
        <div className="flex items-center gap-2 font-medium">
          <Award className="size-5 text-chart-3" />
          我的徽章
          <span className="text-sm font-normal text-muted-foreground tabular-nums">
            点亮了 {overview.earned} / {overview.total} 颗星
          </span>
        </div>
        <Button variant="ghost" size="sm" onClick={() => onNavigate?.('badges')}>
          怎么升级
          <ChevronRight />
        </Button>
      </div>
      <div className="grid grid-cols-7 gap-3 max-md:grid-cols-4">
        {overview.badges.map((b) => (
          <BadgeTile key={b.id} badge={b} />
        ))}
      </div>
    </Card>
  );
};

/** 徽章页的一枚：五级的阶梯，每级的门槛与得到的日期 */
export const BadgeLadder: React.FC<{ badge: Badge }> = ({ badge }) => {
  const style = styleOf(badge);
  return (
    <Card className="flex-row items-center gap-6 px-6 py-5 max-md:flex-col max-md:items-start">
      <div className="flex w-40 shrink-0 flex-col items-center gap-1.5 text-center">
        <BadgeMedal badge={badge} size="lg" />
        <div className="font-semibold">{badge.name}</div>
        <LevelStars level={badge.level} />
        <div className="text-xs text-muted-foreground">现在 {badgeAmount(badge, badge.current)}</div>
      </div>
      <div className="flex min-w-0 flex-1 flex-col gap-3">
        <div className="text-sm text-muted-foreground">{badge.description}</div>
        <div className="grid grid-cols-5 gap-2">
          {badge.targets.map((t, i) => {
            const date = badge.levelDates[i];
            const current = i === badge.level;
            return (
              <div
                key={i}
                className={cn(
                  'flex min-w-0 flex-col gap-1 rounded-lg border px-3 py-2',
                  date ? cn('border-transparent', style.lit, 'ring-1') : current ? 'border-dashed border-foreground/30' : 'border-dashed border-muted-foreground/20 text-muted-foreground',
                )}
              >
                <div className="flex items-center justify-between gap-1 text-xs">
                  <span className="font-medium">{levelName(i + 1)}</span>
                  <LevelStars level={date ? i + 1 : 0} total={i + 1} className="max-sm:hidden" />
                </div>
                <div className="truncate text-sm font-semibold tabular-nums text-foreground">{badgeAmount(badge, t)}</div>
                <div className="truncate text-[11px] text-muted-foreground">
                  {date ? `${formatDate(date)} 得到` : current ? `还差 ${levelLeft(badge)}` : '还没到'}
                </div>
                {current && !date && (
                  <div className="h-1 overflow-hidden rounded-full bg-muted">
                    <div className={cn('h-full rounded-full', style.bar)} style={{ width: `${levelProgress(badge) * 100}%` }} />
                  </div>
                )}
              </div>
            );
          })}
        </div>
      </div>
    </Card>
  );
};

/** 什么时候看看有没有升级：回到首页、今天的学习总结、单词练习结果页，以及练习做完（GROWTH_CHANGED_EVENT） */
const CHECK_PAGES: ReadonlySet<PageKey> = new Set(['home', 'today-summary', 'practice-result']);

/**
 * 徽章升级的庆祝（App 级，D88）：有升了级还没看过的徽章时弹出来，关掉就算看过了。
 * 练习中（专注页）不打扰：只在上面几个页面与练习做完时检查。
 */
export const BadgeCelebration: React.FC<{ page: PageKey; onNavigate: NavigateFn }> = ({ page, onNavigate }) => {
  const [fresh, setFresh] = useState<Badge[]>([]);
  const checking = useRef(false);
  // 检查进行中又来了一次（如练习刚做完）：这次的结果可能没含上新的记录，结束后再查一次
  const again = useRef(false);

  const check = useCallback(async () => {
    if (checking.current) {
      again.current = true;
      return;
    }
    checking.current = true;
    try {
      do {
        again.current = false;
        const result = await studyService.getBadges();
        if (!result.success) continue;
        const news = newFirst(result.data.badges).filter((b) => b.isNew);
        if (news.length > 0) setFresh((cur) => (cur.length > 0 ? cur : news));
      } while (again.current);
    } finally {
      checking.current = false;
    }
  }, []);

  useEffect(() => {
    if (CHECK_PAGES.has(page)) void check();
  }, [page, check]);

  useEffect(() => {
    const onChanged = () => void check();
    window.addEventListener(GROWTH_CHANGED_EVENT, onChanged);
    return () => window.removeEventListener(GROWTH_CHANGED_EVENT, onChanged);
  }, [check]);

  const close = async (thenOpen?: boolean) => {
    const ids = fresh.map((b) => b.id);
    setFresh([]);
    await studyService.markBadgesSeen(ids);
    if (thenOpen) onNavigate('badges');
  };

  const one = fresh.length === 1 ? fresh[0] : null;
  return (
    <Dialog open={fresh.length > 0} onOpenChange={(open) => !open && void close()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader className="items-center text-center">
          <DialogTitle className="text-xl">{one ? `「${one.name}」升到${levelName(one.level)}了` : `${fresh.length} 枚徽章升级了`}</DialogTitle>
          <DialogDescription>{one ? one.description : '你的努力都记下来了'}</DialogDescription>
        </DialogHeader>
        <div className={cn('flex flex-wrap justify-center gap-5 py-4', fresh.length > 3 && 'max-h-80 overflow-y-auto')}>
          {fresh.map((b, i) => {
            const left = levelLeft(b);
            return (
              <div
                key={b.id}
                className="flex w-32 flex-col items-center gap-1.5 text-center animate-in fade-in zoom-in-50 duration-500 fill-mode-backwards"
                style={{ animationDelay: `${i * 120}ms` }}
              >
                <BadgeMedal badge={b} size="lg" />
                <div className="text-sm font-medium">
                  {b.name} · {levelName(b.level)}
                </div>
                <LevelStars level={b.level} />
                <div className="text-xs text-muted-foreground">{left ? `下一级：再 ${left}` : '已经满级了'}</div>
              </div>
            );
          })}
        </div>
        <DialogFooter className="sm:justify-center">
          <Button variant="outline" onClick={() => void close(true)}>
            看看全部徽章
          </Button>
          <Button onClick={() => void close()}>太棒了</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
};
