import React, { useCallback, useEffect, useRef, useState } from 'react';
import { BookA, BookOpen, Headphones, History, Loader2, Play, RotateCw } from 'lucide-react';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card } from '@/components/ui/card';
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';
import { EmptyState } from '@/components/EmptyState/EmptyState';
import { InlineError } from '@/components/InlineError';
import { ListPagination } from '@/components/ListPagination';
import { cn } from '@/lib/utils';
import { passageService } from '@/services/passageService';
import { formatDateTime, formatDuration } from '@/utils/datetime';
import { MODE_TAB_TITLE, PRACTICE_KIND_LABEL, QUESTION_KIND_LABEL, percentText, recordSource } from '@/utils/passage';
import { gradeOf } from '@/utils/practiceGrade';
import type { NavigateFn } from '@/navigation';
import type { PassageMode, PracticeRecord, PracticeRecordQuery, PracticeStats, PracticeStatsQuery } from '@/types/passage';

const MODE_ICON: Record<PassageMode, React.ComponentType<{ className?: string }>> = { reading: BookOpen, listening: Headphones, vocab: BookA };

/** 打开一条记录：完成的回看那一次（只读），没做完的接着做；fromRecords：从练习记录页打开，退出回到那里 */
export function openRecord(r: PracticeRecord, onNavigate?: NavigateFn, fromRecords?: boolean) {
  const back = fromRecords ? { fromRecords: true } : {};
  if (r.status === 'completed') onNavigate?.('passage-practice', { setId: r.setId, mode: r.mode, attemptId: r.attemptId, ...back });
  else onNavigate?.('passage-practice', { setId: r.setId, mode: r.mode, planId: r.planId ?? undefined, ...back });
}

// ==================== 统计 ====================

const Stat: React.FC<{ label: string; value: React.ReactNode; hint?: string }> = ({ label, value, hint }) => (
  <div className="min-w-0">
    <div className="text-xs text-muted-foreground">{label}</div>
    <div className="text-xl font-semibold tabular-nums">{value}</div>
    {hint && <div className="truncate text-xs text-muted-foreground">{hint}</div>}
  </div>
);

/** 最近几次的正确率（旧到新）：细柱，悬停看日期与成绩 */
const TrendBars: React.FC<{ stats: PracticeStats }> = ({ stats }) => (
  <div className="space-y-1.5">
    <div className="text-xs text-muted-foreground">最近 {stats.trend.length} 次的正确率</div>
    <div className="flex h-16 items-end gap-0.5" role="img" aria-label={`最近 ${stats.trend.length} 次的正确率：${stats.trend.map((t) => percentText(t.percent)).join('、')}`}>
      {stats.trend.map((t) => (
        <Tooltip key={t.attemptId}>
          <TooltipTrigger asChild>
            {/* 命中区比柱子大：整列都能悬停 */}
            <div className="flex h-full w-3 items-end">
              <div className="w-full rounded-t-[4px] bg-chart-2" style={{ height: `${Math.max(4, t.percent)}%` }} />
            </div>
          </TooltipTrigger>
          <TooltipContent>
            {formatDateTime(t.completedAt)} · {percentText(t.percent)}
          </TooltipContent>
        </Tooltip>
      ))}
    </div>
  </div>
);

export interface PracticeStatsCardProps {
  query: PracticeStatsQuery;
  /** 变了就重新读（练完、删题组后） */
  refreshKey?: unknown;
  /** 打开全部练习记录 */
  onOpenRecords?: () => void;
  className?: string;
}

/**
 * 素材的练习情况（D86）：练了几次、平均 / 最好 / 最近成绩、最近的成绩变化、按题型的正确率、词汇理解常错的词。
 * 计划里做的与自由练习都算；没做完的只计数。次要信息：读不到时只显示一行错误，不挡住题组列表。
 */
export const PracticeStatsCard: React.FC<PracticeStatsCardProps> = ({ query, refreshKey, onOpenRecords, className }) => {
  const [stats, setStats] = useState<PracticeStats | null>(null);
  const [error, setError] = useState<string | null>(null);
  const key = JSON.stringify(query);
  useEffect(() => {
    let alive = true;
    void passageService.getPracticeStats(JSON.parse(key) as PracticeStatsQuery).then((r) => {
      if (!alive) return;
      if (r.success) {
        setStats(r.data);
        setError(null);
      } else setError(r.error);
    });
    return () => {
      alive = false;
    };
  }, [key, refreshKey]);

  if (error) return <InlineError title="无法读取练习情况">{error}</InlineError>;
  if (!stats) return null;
  const total = stats.attempts + stats.unfinished;
  if (total === 0) return null;
  return (
    <Card className={cn('gap-4 px-5 py-4', className)}>
      <div className="flex items-center gap-2">
        <h2 className="flex-1 text-sm font-semibold">练习情况</h2>
        {onOpenRecords && (
          <Button variant="outline" size="sm" onClick={onOpenRecords}>
            <History />
            练习记录
          </Button>
        )}
      </div>
      <div className="grid grid-cols-4 gap-4">
        <Stat label="完成次数" value={stats.attempts} hint={stats.unfinished > 0 ? `另有 ${stats.unfinished} 次没做完` : `共用时 ${formatDuration(stats.totalTime)}`} />
        <Stat label="平均正确率" value={percentText(stats.averagePercent)} />
        <Stat label="最好" value={percentText(stats.bestPercent)} />
        <Stat label="最近一次" value={percentText(stats.latestPercent)} />
      </div>
      {(stats.trend.length > 1 || stats.byKind.length > 0) && (
        <div className="grid grid-cols-2 gap-6">
          {stats.trend.length > 1 && <TrendBars stats={stats} />}
          {stats.byKind.length > 0 && (
            <div className="space-y-2">
              <div className="text-xs text-muted-foreground">按题型</div>
              {stats.byKind.map((k) => (
                <div key={k.kind} className="space-y-1">
                  <div className="flex justify-between text-xs">
                    <span>{QUESTION_KIND_LABEL[k.kind] ?? k.kind}</span>
                    <span className="tabular-nums text-muted-foreground">
                      {k.answered} 题 · {k.kind === 'open' ? '得分率' : '答对'} {Math.round(k.rate)}%
                    </span>
                  </div>
                  <div className="h-1.5 overflow-hidden rounded-full bg-muted">
                    <div className="h-full rounded-full bg-chart-2" style={{ width: `${Math.min(100, Math.max(0, k.rate))}%` }} />
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      )}
      {stats.wrongWords.length > 0 && (
        <div className="space-y-1.5">
          <div className="text-xs text-muted-foreground">常错的词</div>
          <div className="flex flex-wrap gap-1.5">
            {stats.wrongWords.map((w) => (
              <Badge key={w.word} variant="outline" className="font-normal" title={`做过 ${w.total} 次，错了 ${w.wrong} 次`}>
                {w.word}
                <span className="text-muted-foreground tabular-nums">
                  错 {w.wrong} / {w.total}
                </span>
              </Badge>
            ))}
          </div>
        </div>
      )}
    </Card>
  );
};

// ==================== 记录列表 ====================

const PAGE_SIZE = 20;

const RecordRow: React.FC<{ record: PracticeRecord; showMaterial: boolean; onOpen: () => void }> = ({ record: r, showMaterial, onOpen }) => {
  const Icon = MODE_ICON[r.mode];
  const done = r.status === 'completed';
  // 开放题还没评出分数（评分中或评分失败）：成绩暂时只按客观题算，标出来
  const ungraded = done && r.openTotal != null && r.openTotal > 0 && r.openScore == null;
  const grade = done && r.percent != null ? gradeOf(r.percent) : null;
  return (
    <div className="flex items-center gap-3 px-4 py-3">
      <div className="flex size-8 shrink-0 items-center justify-center rounded-md bg-muted text-muted-foreground">
        <Icon className="size-4" />
      </div>
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-2 text-sm">
          <span className="truncate font-medium">{showMaterial ? r.passageTitle : r.setName}</span>
          {showMaterial && <span className="shrink-0 truncate text-muted-foreground">· {r.setName}</span>}
        </div>
        <div className="truncate text-xs text-muted-foreground">
          {[showMaterial && PRACTICE_KIND_LABEL[r.kind], MODE_TAB_TITLE[r.mode], recordSource(r), formatDateTime(r.completedAt ?? r.startedAt), done && formatDuration(r.activeTime)].filter(Boolean).join(' · ')}
        </div>
      </div>
      {done ? (
        <>
          {ungraded && (
            <Badge variant="outline" className="font-normal text-muted-foreground" title="开放题还没评出分数，成绩暂时只按客观题算">
              待评分
            </Badge>
          )}
          {grade && (
            <Badge variant="outline" className={cn('border-transparent tabular-nums', grade.className)} title={grade.description}>
              {grade.level} · {percentText(r.percent)}
            </Badge>
          )}
          <Button variant="ghost" size="sm" onClick={onOpen}>
            回看
          </Button>
        </>
      ) : (
        <>
          <Badge variant="outline" className="font-normal text-muted-foreground">
            没做完
          </Badge>
          <Button variant="outline" size="sm" onClick={onOpen}>
            <Play />
            接着做
          </Button>
        </>
      )}
    </div>
  );
};

export interface PracticeRecordListProps {
  query: Omit<PracticeRecordQuery, 'limit' | 'offset'>;
  /** 列表跨素材时显示素材名（练习记录页）；素材里只显示题组名 */
  showMaterial?: boolean;
  onNavigate?: NavigateFn;
  emptyTitle?: string;
  /** 空列表的说明（默认：做完会记在这里） */
  emptyDescription?: string;
  /** 从练习记录页打开：回看 / 接着做之后回到练习记录页 */
  fromRecords?: boolean;
  className?: string;
}

/** 练习记录列表（分页）：没做完的在前（接着做），其余新到旧（回看） */
export const PracticeRecordList: React.FC<PracticeRecordListProps> = ({ query, showMaterial = false, onNavigate, emptyTitle = '还没有练习记录', emptyDescription = '做完一套题后，每一次的成绩都会记在这里', fromRecords, className }) => {
  const [page, setPage] = useState(1);
  const [data, setData] = useState<{ items: PracticeRecord[]; total: number } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const key = JSON.stringify(query);
  // 筛选变了回到第一页
  useEffect(() => setPage(1), [key]);
  // 请求序号：筛选、翻页连着变时只采用最后一次请求的结果（先发的可能后回来）
  const seq = useRef(0);
  useEffect(
    () => () => {
      seq.current += 1;
    },
    [],
  );
  const load = useCallback(async () => {
    const mine = ++seq.current;
    setError(null);
    const r = await passageService.getPracticeRecords({ ...(JSON.parse(key) as PracticeRecordQuery), limit: PAGE_SIZE, offset: (page - 1) * PAGE_SIZE });
    if (mine !== seq.current) return;
    if (r.success) setData(r.data);
    else setError(r.error);
  }, [key, page]);
  useEffect(() => {
    void load();
  }, [load]);

  if (error)
    return (
      <InlineError title="无法读取练习记录">
        {error}
        <Button variant="outline" size="sm" className="ml-2 h-7" onClick={() => void load()}>
          <RotateCw />
          重试
        </Button>
      </InlineError>
    );
  if (!data)
    return (
      <div className="flex items-center justify-center py-10 text-sm text-muted-foreground" role="status">
        <Loader2 className="mr-2 size-4 animate-spin" />
        正在读取…
      </div>
    );
  if (data.total === 0) return <EmptyState icon={<History />} title={emptyTitle} description={emptyDescription} />;
  return (
    <div className={cn('flex flex-col gap-3', className)}>
      <Card className="gap-0 divide-y py-0">
        {data.items.map((r) => (
          <RecordRow key={r.attemptId} record={r} showMaterial={showMaterial} onOpen={() => openRecord(r, onNavigate, fromRecords)} />
        ))}
      </Card>
      <ListPagination page={page} pageSize={PAGE_SIZE} total={data.total} onChange={setPage} unit="次" hideSinglePage />
    </div>
  );
};

export interface PracticeRecordsDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title: string;
  query: Omit<PracticeRecordQuery, 'limit' | 'offset'>;
  onNavigate?: NavigateFn;
}

/** 素材 / 题组的练习记录弹窗（一屏看完、回到原处，D83） */
export const PracticeRecordsDialog: React.FC<PracticeRecordsDialogProps> = ({ open, onOpenChange, title, query, onNavigate }) => (
  <Dialog open={open} onOpenChange={onOpenChange}>
    <DialogContent className="flex max-h-[85vh] flex-col sm:max-w-2xl">
      <DialogHeader>
        <DialogTitle>{title}</DialogTitle>
        <DialogDescription>计划里做的和自由练习都在这里；点「回看」看当时的每道题</DialogDescription>
      </DialogHeader>
      <div className="-mx-1 min-h-0 flex-1 overflow-y-auto px-1">{open && <PracticeRecordList query={query} onNavigate={onNavigate} />}</div>
    </DialogContent>
  </Dialog>
);
