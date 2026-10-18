import React, { useEffect, useMemo, useState } from 'react';
import { MaterialToolbar } from '@/components/MaterialToolbar/MaterialToolbar';
import { FolderOpen, ListChecks, Plus } from 'lucide-react';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { useToday } from '@/hooks/useToday';
import { PLAN_SECTIONS, sectionOf, type PlanSection } from '@/utils/planGroups';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Skeleton } from '@/components/ui/skeleton';
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { usePlanPractice } from '@/hooks/usePlanPractice';
import { EmptyState } from '@/components/EmptyState/EmptyState';
import { PageHeader } from '@/components/PageHeader/PageHeader';
import { PlanSummaryCard } from '@/components/PlanSummaryCard/PlanSummaryCard';
import { studyService } from '@/services/studyService';
import { calendarService } from '@/services/calendarService';
import { passageService } from '@/services/passageService';
import { useAsyncData } from '@/hooks/useAsyncData';
import { useJobs, useOnJobFinished } from '@/hooks/useJobs';
import { isJobActive } from '@/types/job';
import { isReceiveDone } from '@/types/lan';
import { openCreatePlan, PLANS_CHANGED_EVENT, type NavigateFn } from '@/navigation';
import type { PracticeMode, StudyPlanWithProgress } from '@/types';
import { PRACTICE_MODE_LABEL } from '@/types/study';
import { PageError } from '@/components/PageError';
import { SortSelect, useSortPref } from '@/components/SortSelect';
import { byInstant, byNumber, byText, sortItems, type SortOption } from '@/utils/sorting';
import { SelectionBar, useSelection } from '@/components/MaterialSelection/MaterialSelection';
import { BatchSendButton } from '@/components/SendToDevice';

export interface StudyPlansPageProps {
  /** Navigation handler */
  onNavigate?: NavigateFn;
}

/** 页签（D79）：在学 / 已结束 */
type Tab = 'learning' | 'ended';
/** 练习方法筛选 */
type MethodFilter = 'all' | PracticeMode;

/** 计划排序（在每个分组内排） */
const PLAN_SORTS: SortOption<StudyPlanWithProgress>[] = [
  { value: 'recent', label: '最近创建', compare: byInstant((p) => p.created_at) },
  { value: 'end', label: '结束日期最近', compare: byText<StudyPlanWithProgress>((p) => p.end_date ?? '9999') },
  { value: 'name', label: '名称', compare: byText((p) => p.name) },
  { value: 'progress', label: '进度最高', compare: byNumber((p) => p.progress_percentage) },
];

/**
 * 学习计划列表（D79）：页签（在学 / 已结束，带数量）+ 按名字搜索、按练习方法筛选、排序；
 * 「在学」按今天要做什么分组（创建中 → 今天要学 → 今天已学完 → 之后开始 → 今天没有安排 → 已暂停，`utils/planGroups.ts`），
 * 「已结束」分已完成 / 已结束；没有计划的组不显示。
 * 功能清单见 .claude/work/ui-shadcn-migration/feature-inventory.md §2。
 */
export const StudyPlansPage: React.FC<StudyPlansPageProps> = ({ onNavigate }) => {
  const { data: studyPlans, loading, error, refresh } = useAsyncData(async () => {
    const result = await studyService.getAllStudyPlans();
    if (result.success) {
      return result.data;
    } else {
      throw new Error(result.error);
    }
  });
  // 计划卡日程栏的“今天”（单词日程 + 到期短文）；拿不到时卡片退回显示图例
  const { data: today, refresh: refreshToday } = useAsyncData(async () => {
    const [schedules, passages] = await Promise.all([calendarService.getTodayStudySchedules(), passageService.getTodayPassageTasks()]);
    return { schedules: schedules.success ? schedules.data : [], passages: passages.success ? passages.data : [] };
  });
  // 收到别的电脑发来的计划后刷新
  useOnJobFinished((job) => {
    // 收到别的电脑发来的计划、AI 给新计划起好了名字（D78）、计划准备好了后刷新
    if (!isReceiveDone(job) && job.kind !== 'plan_naming' && job.kind !== 'plan_prepare') return;
    void refresh();
    void refreshToday();
  });
  // 新建了计划（弹窗里建好留在这里）：重新读
  useEffect(() => {
    const reload = () => {
      void refresh();
      void refreshToday();
    };
    window.addEventListener(PLANS_CHANGED_EVENT, reload);
    return () => window.removeEventListener(PLANS_CHANGED_EVENT, reload);
  }, [refresh, refreshToday]);
  const [tab, setTab] = useState<Tab>('learning');
  const [query, setQuery] = useState('');
  const [method, setMethod] = useState<MethodFilter>('all');
  const [sortBy, setSortBy] = useSortPref('plans', PLAN_SORTS);
  const todayKey = useToday();

  /** 正在准备的计划（D76「准备学习计划」还没做完）：放在最上面的「创建中」，好找、好看进度；准备好后回到它该在的分组 */
  const jobs = useJobs();
  const preparingIds = useMemo(
    () =>
      new Set(
        jobs
          .filter((j) => j.kind === 'plan_prepare' && isJobActive(j))
          .map((j) => (j.link?.params as { planId?: number } | null)?.planId)
          .filter((id): id is number => typeof id === 'number')
      ),
    [jobs]
  );

  /** 每个分组里的计划（先按搜索与练习方法筛，再在组内排序） */
  const bySection = useMemo(() => {
    const q = query.trim().toLowerCase();
    const map = new Map<PlanSection, StudyPlanWithProgress[]>();
    for (const plan of sortItems(studyPlans ?? [], PLAN_SORTS, sortBy)) {
      if (q && !plan.name.toLowerCase().includes(q) && !(plan.description ?? '').toLowerCase().includes(q)) continue;
      if (method !== 'all' && (plan.total_words === 0 || plan.practice_mode !== method)) continue;
      const section = sectionOf({
        status: plan.unified_status,
        startDate: plan.start_date,
        // 只有还没开始的新计划算「创建中」；在学的计划调整内容时留在原来的分组
        preparing: preparingIds.has(plan.id) && plan.unified_status === 'Pending',
        schedule: today?.schedules.find((t) => t.plan_id === plan.id),
        passages: today?.passages.filter((t) => t.planId === plan.id) ?? [],
        today: todayKey,
      });
      map.set(section, [...(map.get(section) ?? []), plan]);
    }
    return map;
  }, [studyPlans, sortBy, query, method, preparingIds, today, todayKey]);
  const sectionsOf = (t: Tab) => PLAN_SECTIONS.filter((sec) => sec.ended === (t === 'ended'));
  const countOf = (t: Tab) => sectionsOf(t).reduce((n, sec) => n + (bySection.get(sec.key)?.length ?? 0), 0);

  const handlePlanClick = (planId: number) => {
    onNavigate?.('plan-detail', { planId });
  };

  const handleStudyStart = usePlanPractice(studyPlans, onNavigate);

  // 多选：当前页签里看得见的计划（与素材库一致：悬停勾选，选择栏替换页签行）
  const visiblePlans = useMemo(() => sectionsOf(tab).flatMap((sec) => bySection.get(sec.key) ?? []), [bySection, tab]);
  const selection = useSelection(useMemo(() => visiblePlans.map((p) => p.id), [visiblePlans]));

  const renderPlans = (plans: StudyPlanWithProgress[]) => (
    <div className="flex flex-col gap-3">
      {plans.map((plan) => (
        <PlanSummaryCard
          key={plan.id}
          plan={plan}
          onOpen={handlePlanClick}
          onAction={handleStudyStart}
          todaySchedule={today?.schedules.find((t) => t.plan_id === plan.id)}
          todayPassages={today?.passages.filter((t) => t.planId === plan.id)}
          select={{ checked: selection.selected.has(plan.id), selecting: selection.selecting, onToggle: () => selection.toggle(plan.id) }}
        />
      ))}
    </div>
  );

  const renderContent = () => {
    if (loading) {
      return (
        <div className="flex flex-col gap-3">
          {[0, 1, 2].map((i) => <Skeleton key={i} className="h-24 rounded-xl" />)}
        </div>
      );
    }

    const groups = sectionsOf(tab)
      .map((sec) => ({ key: sec.key, label: sec.label, plans: bySection.get(sec.key) ?? [] }))
      .filter((g) => g.plans.length > 0);
    const filtering = Boolean(query.trim()) || method !== 'all';
    if (groups.length === 0 && (filtering || (studyPlans ?? []).length > 0)) {
      return <EmptyState icon={<FolderOpen />} title={filtering ? '没有符合条件的计划' : tab === 'learning' ? '没有在学的计划' : '没有已结束的计划'} />;
    }
    if (groups.length === 0) {
      return (
        <EmptyState
          icon={<ListChecks />}
          title="还没有学习计划"
          action="新建学习计划"
          actionIcon={<Plus />}
          onAction={openCreatePlan}
        />
      );
    }
    return (
      <div className="flex flex-col gap-6">
        {groups.map((g) => (
          <section key={g.key} className="flex flex-col gap-3">
            <h2 className="flex items-center gap-2 text-base font-semibold">
              {g.label}
              <Badge variant="secondary" className="tabular-nums">{g.plans.length}</Badge>
            </h2>
            {renderPlans(g.plans)}
          </section>
        ))}
      </div>
    );
  };

  return (
    <div className="mx-auto flex w-full max-w-[1400px] flex-col gap-6 px-8 py-7">
      <PageHeader
        title="计划"
        actions={
          <Button onClick={openCreatePlan}>
            <Plus />
            新建学习计划
          </Button>
        }
      />

      {error && (
        <PageError title="无法加载学习计划" message={error.message} onRetry={refresh} />
      )}

      {selection.selecting ? (
        <SelectionBar selection={selection} unit="个计划">
          <BatchSendButton items={selection.ids.map((id) => ({ kind: 'plan', id }))} title={`${selection.selected.size} 个学习计划`} />
        </SelectionBar>
      ) : (
      <div className="flex flex-col gap-4">
        <Tabs value={tab} onValueChange={(v) => setTab(v as Tab)}>
          <TabsList>
            {(['learning', 'ended'] as const).map((t) => (
              <TabsTrigger key={t} value={t} className="gap-1.5 px-3">
                {t === 'learning' ? '在学' : '已结束'}
                {!loading && <span className="text-xs text-muted-foreground tabular-nums">{countOf(t)}</span>}
              </TabsTrigger>
            ))}
          </TabsList>
        </Tabs>
        {/* 与素材库同一个工具栏（D83）：搜索 → 筛选与排序 → 重置 → 数量 */}
        <MaterialToolbar
          search={query}
          onSearch={setQuery}
          searchPlaceholder="搜索计划"
          activeCount={(query.trim() ? 1 : 0) + (method !== 'all' ? 1 : 0)}
          onReset={() => {
            setQuery('');
            setMethod('all');
          }}
          countText={loading ? undefined : `共 ${countOf(tab)} 个`}
        >
          <Select value={method} onValueChange={(v) => setMethod(v as MethodFilter)}>
            <SelectTrigger className="w-32" aria-label="练习方法">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="all">全部方法</SelectItem>
              {(['standard', 'sprint', 'thorough'] as const).map((m) => (
                <SelectItem key={m} value={m}>
                  {PRACTICE_MODE_LABEL[m]}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          <SortSelect value={sortBy} options={PLAN_SORTS} onChange={setSortBy} />
        </MaterialToolbar>
      </div>
      )}

      {renderContent()}
    </div>
  );
};
