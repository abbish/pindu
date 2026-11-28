import React, { useCallback, useEffect, useMemo, useState } from 'react';
import { ChevronDown, ClipboardCheck, Copy, FileText, ListChecks, Play, Plus, ScanText, SearchX, Sparkles, Trash2 } from 'lucide-react';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card } from '@/components/ui/card';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { MetricCard } from '@/components/MetricCard/MetricCard';
import { Skeleton } from '@/components/ui/skeleton';
import { EmptyState } from '@/components/EmptyState/EmptyState';
import { PageError } from '@/components/PageError';
import { PageHeader } from '@/components/PageHeader/PageHeader';
import { MaterialToolbar, TagChips } from '@/components/MaterialToolbar/MaterialToolbar';
import { SortSelect, useSortPref } from '@/components/SortSelect';
import { ListPagination, usePagination } from '@/components/ListPagination';
import { JobProgress, activeJobFor } from '@/components/Jobs';
import { BatchDeleteDialog, CardMenu, CardMenuButton, type CardAction } from '@/components/MaterialSelection/MaterialSelection';
import { SEND_LABEL, SendIcon, sendToDevice } from '@/components/SendToDevice';
import { useJobs, useOnJobFinished } from '@/hooks/useJobs';
import { isReceiveDone } from '@/types/lan';
import { cn } from '@/lib/utils';
import { examService } from '@/services/examService';
import { formatRelative } from '@/utils/datetime';
import { byInstant, byText, sortItems, type SortOption } from '@/utils/sorting';
import { EXAM_JOB_KINDS, examFacts, examStatusText } from '@/utils/exam';
import { SKILL_LABEL, type ExamSummary } from '@/types/exam';
import type { NavigateFn } from '@/navigation';

export interface ExamLibraryPageProps {
  /** 标签页里嵌入：只看这个标签的试卷（不显示页头与标签筛选） */
  tagId?: number;
  onNavigate: NavigateFn;
}

const EXAM_SORTS: SortOption<ExamSummary>[] = [
  { value: 'recent', label: '最近修改', compare: byInstant((e) => e.updatedAt) },
  { value: 'created', label: '最近添加', compare: byInstant((e) => e.createdAt) },
  { value: 'name', label: '名称', compare: byText((e) => e.title) },
];

const STATUS_FILTERS = [
  ['all', '全部状态'],
  ['ready', '已完成'],
  ['draft', '未完成'],
] as const;

const ORIGIN_FILTERS = [
  ['all', '全部来源'],
  ['generated', 'AI 出卷'],
  ['transcribed', '原卷录入'],
] as const;

/** 试卷卡片：整张可点进入详情；⋯ 菜单与右键菜单是同一组操作 */
const ExamCard: React.FC<{ exam: ExamSummary; onNavigate: NavigateFn; onDelete: () => void; busy?: React.ReactNode }> = ({ exam: e, onNavigate, onDelete, busy }) => {
  const open = () => onNavigate('exam-detail', { examId: e.id });
  const actions: CardAction[] = [
    { label: '打开', icon: <FileText />, onSelect: open },
    { label: '开始考试', icon: <Play />, onSelect: () => onNavigate('exam-practice', { examId: e.id }), disabled: e.status !== 'ready' },
    { label: '照这份的结构新建…', icon: <Copy />, onSelect: () => onNavigate('create-exam', { copyFromExamId: e.id }), disabled: e.sectionCount === 0 },
    { label: SEND_LABEL, icon: <SendIcon />, onSelect: () => sendToDevice({ items: [{ kind: 'exam', id: e.id }], title: e.title }) },
    { label: '删除试卷…', icon: <Trash2 />, onSelect: onDelete, destructive: true, separator: true },
  ];
  return (
    <CardMenu actions={actions}>
      <Card className="group relative cursor-default gap-3 px-5 py-4 transition-colors select-none hover:border-ring/60" onClick={open}>
        <div className="flex items-start gap-2">
          <div className="min-w-0 flex-1">
            <div className="truncate text-[15px] font-semibold">{e.title}</div>
            <div className="mt-0.5 text-xs text-muted-foreground">
              {e.origin === 'transcribed' ? '照原卷录入' : e.examStyle ? `参照 ${e.examStyle}` : '自定义结构'} · {formatRelative(e.updatedAt)}
            </div>
          </div>
          <div className="-mt-1 -mr-2 flex shrink-0 items-center">
            <CardMenuButton actions={actions} />
          </div>
        </div>
        <div className="flex flex-wrap gap-1">
          {e.skills.map((s) => (
            <Badge key={s} variant="outline" className="font-normal">
              {SKILL_LABEL[s]}
            </Badge>
          ))}
        </div>
        <TagChips tags={e.tags} />
        {busy ?? (
          <div className="flex items-center justify-between gap-2 text-xs">
            <span className="text-muted-foreground">{examFacts(e)}</span>
            <span className={cn('shrink-0', e.status === 'ready' ? 'text-primary' : 'text-muted-foreground')}>{examStatusText(e)}</span>
          </div>
        )}
      </Card>
    </CardMenu>
  );
};

/**
 * 素材库 · 试卷库：顶部统计（试卷 / 题目 / 已完成）+ 搜索 / 标签 / 状态 / 来源筛选 + 排序 + 试卷卡片网格（与短文库等素材库首页同一模式）。
 * 新建：AI 出卷，或照原卷录入（D91）。
 */
export const ExamLibraryPage: React.FC<ExamLibraryPageProps> = ({ tagId, onNavigate }) => {
  const embedded = tagId !== undefined;
  const [exams, setExams] = useState<ExamSummary[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [query, setQuery] = useState('');
  const [tag, setTag] = useState(embedded ? String(tagId) : 'all');
  const [status, setStatus] = useState<(typeof STATUS_FILTERS)[number][0]>('all');
  const [origin, setOrigin] = useState<(typeof ORIGIN_FILTERS)[number][0]>('all');
  const [sortBy, setSortBy] = useSortPref('exams', EXAM_SORTS);
  const [toDelete, setToDelete] = useState<ExamSummary[] | null>(null);
  const jobs = useJobs();

  const load = useCallback(async () => {
    setError(null);
    const result = await examService.getExams();
    if (result.success) setExams(result.data);
    else setError(result.error);
  }, []);

  useEffect(() => {
    void load();
  }, [load]);
  // 规划、出题完成，或收到别的电脑发来的试卷：刷新
  useOnJobFinished((job) => {
    if (EXAM_JOB_KINDS.includes(job.kind) || isReceiveDone(job)) void load();
  });

  const visible = useMemo(() => {
    if (!exams) return null;
    const q = query.trim().toLowerCase();
    const shown = exams.filter(
      (e) =>
        (tag === 'all' || e.tags.some((t) => String(t.id) === tag)) &&
        (status === 'all' || e.status === status) &&
        (origin === 'all' || e.origin === origin) &&
        (!q || e.title.toLowerCase().includes(q) || (e.examStyle ?? '').toLowerCase().includes(q) || e.tags.some((t) => t.name.toLowerCase().includes(q)))
    );
    return sortItems(shown, EXAM_SORTS, sortBy);
  }, [exams, query, tag, status, origin, sortBy]);
  const pager = usePagination(visible, { id: embedded ? `exams-tag-${tagId}` : 'exams', resetKey: `${query}|${tag}|${status}|${origin}|${sortBy}` });

  // 只统计试卷本身；考试成绩在试卷详情的「成绩记录」
  const metrics = [
    { label: '试卷', value: exams?.length ?? 0, unit: '份', icon: ClipboardCheck },
    { label: '题目', value: (exams ?? []).reduce((sum, e) => sum + e.itemCount, 0), unit: '道', icon: ListChecks },
    { label: '已完成', value: (exams ?? []).filter((e) => e.status === 'ready').length, unit: '份', icon: Play },
  ];
  const create = () => onNavigate('create-exam', { mode: 'generate' });
  const transcribe = () => onNavigate('create-exam', { mode: 'transcribe' });

  const body = () => {
    if (error) return <PageError title="无法加载试卷库" message={error} onRetry={load} />;
    if (!visible || !exams)
      return (
        <div className="grid grid-cols-3 gap-4 max-md:grid-cols-1">
          {Array.from({ length: 6 }, (_, i) => (
            <Skeleton key={i} className="h-36 rounded-xl" />
          ))}
        </div>
      );
    if (exams.length === 0)
      return (
        <EmptyState icon={<ClipboardCheck />} title="还没有试卷">
          <div className="flex gap-2">
            <Button onClick={create}>
              <Sparkles />
              AI 出卷
            </Button>
            <Button variant="outline" onClick={transcribe}>
              <ScanText />
              照原卷录入
            </Button>
          </div>
        </EmptyState>
      );
    if (visible.length === 0) return <EmptyState icon={<SearchX />} title={query.trim() ? `没有匹配「${query.trim()}」的试卷` : '没有这类试卷'} />;
    return (
      <>
        <div ref={pager.anchorRef} className="grid grid-cols-3 gap-4 max-md:grid-cols-1">
          {(pager.pageItems ?? []).map((e) => {
            const job = activeJobFor(jobs, EXAM_JOB_KINDS, 'examId', e.id);
            return (
              <ExamCard
                key={e.id}
                exam={e}
                onNavigate={onNavigate}
                onDelete={() => setToDelete([e])}
                busy={job ? <JobProgress job={job} fallback="AI 正在处理这份试卷" /> : undefined}
              />
            );
          })}
        </div>
        <ListPagination page={pager.page} pageSize={pager.pageSize} total={pager.total} onChange={pager.setPage} hideSinglePage unit="份" />
      </>
    );
  };

  return (
    <div className={embedded ? 'flex flex-col gap-6' : 'mx-auto flex w-full max-w-[1400px] flex-col gap-6 px-8 py-7'}>
      {!embedded && (
        <PageHeader
          title="试卷库"
          actions={
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button>
                  <Plus />
                  新建试卷
                  <ChevronDown className="opacity-70" />
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end" className="w-52">
                <DropdownMenuItem onSelect={create}>
                  <Sparkles />
                  AI 出卷…
                </DropdownMenuItem>
                <DropdownMenuItem onSelect={transcribe}>
                  <ScanText />
                  照原卷录入…
                </DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>
          }
        />
      )}
      <section aria-label="试卷统计" className={cn('grid grid-cols-3 gap-3', embedded && 'hidden')}>
        {metrics.map((m) => (
          <MetricCard key={m.label} {...m} loading={exams === null && !error} />
        ))}
      </section>

      <MaterialToolbar
        search={query}
        onSearch={setQuery}
        searchPlaceholder="搜索试卷"
        tag={embedded ? null : { kind: 'exam', value: tag, onChange: setTag, onTagsChanged: load }}
        activeCount={(query ? 1 : 0) + (!embedded && tag !== 'all' ? 1 : 0) + (status !== 'all' ? 1 : 0) + (origin !== 'all' ? 1 : 0)}
        onReset={() => {
          setQuery('');
          if (!embedded) setTag('all');
          setStatus('all');
          setOrigin('all');
        }}
        countText={exams ? `共 ${visible?.length ?? 0} 份` : undefined}
      >
        <Select value={status} onValueChange={(v) => setStatus(v as typeof status)}>
          <SelectTrigger className="w-32" aria-label="状态">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {STATUS_FILTERS.map(([v, label]) => (
              <SelectItem key={v} value={v}>
                {label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <Select value={origin} onValueChange={(v) => setOrigin(v as typeof origin)}>
          <SelectTrigger className="w-32" aria-label="来源">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {ORIGIN_FILTERS.map(([v, label]) => (
              <SelectItem key={v} value={v}>
                {label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <SortSelect value={sortBy} options={EXAM_SORTS} onChange={setSortBy} />
      </MaterialToolbar>
      {body()}
      <BatchDeleteDialog
        items={toDelete}
        onClose={() => setToDelete(null)}
        unit="份试卷"
        description="试卷的题目与考试成绩会一起删除；它用到的短文还留在短文库里。"
        nameOf={(e: ExamSummary) => e.title}
        remove={(e: ExamSummary) => examService.deleteExam(e.id)}
        onDone={load}
      />
    </div>
  );
};
