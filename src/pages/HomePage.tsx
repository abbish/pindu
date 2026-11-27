import React, { useEffect, useState } from 'react';
import { CalendarPlus, CircleCheckBig, ClipboardCheck, Flame, Plus, Target, Trophy } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Skeleton } from '@/components/ui/skeleton';
import { usePlanPractice } from '@/hooks/usePlanPractice';
import { useToast } from '@/components/Toast/ToastContainer';
import { IncompletePracticeModal } from '@/components/IncompletePracticeModal';
import { ContinuePracticeBanner } from '@/components/ContinuePracticeBanner/ContinuePracticeBanner';
import { PlanSummaryCard } from '@/components/PlanSummaryCard/PlanSummaryCard';
import { LearningHeatmap } from '@/components/LearningHeatmap/LearningHeatmap';
import { MetricCard } from '@/components/MetricCard/MetricCard';
import { EmptyState } from '@/components/EmptyState/EmptyState';
import { PageHeader } from '@/components/PageHeader/PageHeader';
import { studyService } from '@/services/studyService';
import { calendarService } from '@/services/calendarService';
import { practiceService } from '@/services/practiceService';
import { passageService } from '@/services/passageService';
import { examService } from '@/services/examService';
import type { PlanExamTask } from '@/types/exam';
import { PLAN_EXAM_STATUS, canTakePlanExam } from '@/utils/examDisplay';
import { formatDate } from '@/utils/datetime';
import { useAsyncData } from '@/hooks/useAsyncData';
import { type PracticeSession } from '@/types/study';
import { openCreatePlan, PLANS_CHANGED_EVENT, type NavigateFn } from '@/navigation';
import { claimLaunchReminder } from '@/utils/incompletePractice';
import { PageError } from '@/components/PageError';

export interface HomePageProps {
  /** Navigation handler */
  onNavigate?: NavigateFn;
}

/** 区块标题 + 右侧链接（如“查看全部”） */
const SectionHeader: React.FC<{ title: string; onViewAll?: () => void; viewAllLabel?: string }> = ({
  title,
  onViewAll,
  viewAllLabel = '查看全部',
}) => (
  <div className="flex min-h-8 items-center justify-between">
    <h2 className="text-base font-semibold">{title}</h2>
    {onViewAll && (
      <Button variant="ghost" size="sm" onClick={onViewAll}>
        {viewAllLabel}
      </Button>
    )}
  </div>
);

/**
 * 今天该考的模拟考试（计划里排到今天或过了日期还没考的）：与「继续上次练习」同样的横条，一场一行。
 * 计划暂停 / 结束或试卷还没出好题时只显示状态，不能开始。
 */
const TodayExams: React.FC<{ tasks: PlanExamTask[]; onStart: (task: PlanExamTask) => void; onOpenPlan: (planId: number) => void }> = ({ tasks, onStart, onOpenPlan }) => {
  if (tasks.length === 0) return null;
  return (
    <section aria-label="今天的模拟考试" className="flex flex-col divide-y rounded-lg border bg-card">
      {tasks.map((task) => (
        <div key={task.id} className="flex items-center gap-4 px-4 py-3">
          <ClipboardCheck className="size-5 shrink-0 text-primary" aria-hidden="true" />
          <div className="flex min-w-0 flex-1 flex-wrap items-baseline gap-x-2 text-sm">
            <span className="font-medium">模拟考试</span>
            <span className="truncate text-muted-foreground">
              <button type="button" className="hover:underline" onClick={() => onOpenPlan(task.planId)}>
                {task.planName}
              </button>{' '}
              · {task.title}
            </span>
            {task.status === 'overdue' && <span className="text-xs text-warning">{PLAN_EXAM_STATUS.overdue.label} · {formatDate(task.scheduledDate)}</span>}
          </div>
          {canTakePlanExam(task) ? (
            <Button size="sm" className="shrink-0" onClick={() => onStart(task)}>
              开始考试
            </Button>
          ) : (
            <span className="shrink-0 text-xs text-muted-foreground">{task.examStatus === 'draft' ? '还没出好题' : task.planStatus === 'Paused' ? '计划已暂停' : '计划已结束'}</span>
          )}
        </div>
      ))}
    </section>
  );
};

/** 首页数据：各数据源分别加载，失败的按来源列出（不影响其它区块显示） */
async function loadHomeData() {
  const [studyPlans, todaySchedules, statistics, activity, passageTasks, examTasks] = await Promise.all([
    studyService.getAllStudyPlans(),
    // 后端会先把今天到期的复习同步进今天的日程
    calendarService.getTodayStudySchedules(),
    studyService.getStudyStatistics(),
    // 热力图最多显示 53 周
    studyService.getDailyLearningActivity(53 * 7),
    passageService.getTodayPassageTasks(),
    examService.getTodayExamTasks(),
  ]);
  const sources = [
    ['学习计划', studyPlans],
    ['今天的日程', todaySchedules],
    ['学习统计', statistics],
    ['学习热力图', activity],
    ['今天的做题与朗读', passageTasks],
    ['今天的模拟考试', examTasks],
  ] as const;
  return {
    studyPlans: studyPlans.success ? studyPlans.data : [],
    todaySchedules: todaySchedules.success ? todaySchedules.data : [],
    statistics: statistics.success ? statistics.data : null,
    activity: activity.success ? activity.data : [],
    passageTasks: passageTasks.success ? passageTasks.data : [],
    // 今天还没考的（考过的不再列）
    examTasks: examTasks.success ? examTasks.data.filter((t) => t.status !== 'completed') : [],
    errors: sources.flatMap(([label, r]) => (r.success ? [] : [`${label}：${r.error}`])),
  };
}

/**
 * 首页：继续上次练习 → 学习计划 → 学习统计。今天要做的（单词日程 + 到期短文）并在计划卡里：
 * 日程栏显示今天的内容，「继续学习」接着做今天没做完的（`utils/planToday.ts`）。
 * 词汇本、短文库在侧边栏「素材库」，首页不再单列（2026-10-07 用户确认）。
 * 功能清单见 .claude/work/ui-shadcn-migration/feature-inventory.md §1。
 */
export const HomePage: React.FC<HomePageProps> = ({ onNavigate }) => {
  const toast = useToast();

  // 未完成练习相关状态
  const [incompleteSessions, setIncompleteSessions] = useState<PracticeSession[]>([]);
  const [showIncompleteModal, setShowIncompleteModal] = useState(false);

  const { data, loading, refresh } = useAsyncData(loadHomeData);
  // 新建了计划（弹窗里建好留在首页）：重新读
  useEffect(() => {
    const reload = () => void refresh();
    window.addEventListener(PLANS_CHANGED_EVENT, reload);
    return () => window.removeEventListener(PLANS_CHANGED_EVENT, reload);
  }, [refresh]);

  // 未完成练习：每次进首页都读取，用于首页「继续上次练习」条
  useEffect(() => {
    let cancelled = false;
    practiceService.getIncompletePracticeSessions().then(result => {
      if (!cancelled && result.success) setIncompleteSessions(result.data);
    });
    return () => {
      cancelled = true;
    };
  }, []);

  // 提醒弹框：每次启动只在第一次进首页时检查一次（回到首页、刚退出练习都不再打断）
  useEffect(() => {
    const timer = setTimeout(async () => {
      if (!claimLaunchReminder()) return;
      const result = await practiceService.getIncompletePracticeSessions();
      if (result.success && result.data.length > 0) {
        setIncompleteSessions(result.data);
        setShowIncompleteModal(true);
      }
    }, 1500);
    return () => clearTimeout(timer);
  }, []);

  // 只显示正式计划（排除已删除、草稿）
  const studyPlans = (data?.studyPlans ?? []).filter(
    (plan) => plan.unified_status !== 'Deleted' && plan.unified_status !== 'Draft'
  );
  const statistics = data?.statistics || {
    total_words_learned: 0,
    words_mastered: 0,
    average_accuracy: 0,
    streak_days: 0,
  };

  const handlePlanClick = (planId: number) => {
    onNavigate?.('plan-detail', { planId });
  };


  const handleStudyStart = usePlanPractice(studyPlans, onNavigate, 'home');

  const handleCreatePlan = () => {
    openCreatePlan();
  };

  const handleContinuePractice = (session: PracticeSession) => {
    setShowIncompleteModal(false);
    onNavigate?.('word-practice', {
      planId: session.planId,
      scheduleId: session.scheduleId,
      sessionId: session.sessionId,
      returnTo: 'home',
    });
  };

  const handleDiscardPractice = async (session: PracticeSession) => {
    const result = await practiceService.cancelPracticeSession(session.sessionId);
    if (!result.success) {
      toast.showError('无法放弃这次练习', result.error);
      return;
    }
    const remaining = incompleteSessions.filter((s) => s.sessionId !== session.sessionId);
    setIncompleteSessions(remaining);
    if (remaining.length === 0) setShowIncompleteModal(false);
    toast.showSuccess('已放弃这次练习');
  };

  const passageTasks = data?.passageTasks ?? [];
  const todaySchedules = data?.todaySchedules ?? [];
  const errors = data?.errors ?? [];

  const stats = [
    { label: '已学单词', value: String(statistics.total_words_learned || 0), unit: '个', icon: CircleCheckBig, tip: '练过一次的单词' },
    { label: '已掌握单词', value: String(statistics.words_mastered || 0), unit: '个', icon: Trophy, tip: '已经掌握的单词（含点了「我已掌握」的）' },
    { label: '一次答对率', value: (statistics.average_accuracy || 0).toFixed(0), unit: '%', icon: Target, tip: '每一步第一次作答就写对的比例' },
    { label: '连续学习', value: String(statistics.streak_days || 0), unit: '天', icon: Flame },
  ];
  const activity = data?.activity ?? [];

  return (
    <div className="mx-auto flex w-full max-w-[1400px] flex-col gap-6 px-8 py-7">
      {/* 页头：欢迎语 + 快捷操作 */}
      <PageHeader
        title="欢迎回来"
        actions={
          <Button onClick={handleCreatePlan}>
            <CalendarPlus />
            新建学习计划
          </Button>
        }
      />

      {/* 继续上次练习（提醒弹框关掉后的常驻入口） */}
      {!showIncompleteModal && (
        <ContinuePracticeBanner
          sessions={incompleteSessions}
          onContinue={handleContinuePractice}
          onShowAll={() => setShowIncompleteModal(true)}
        />
      )}

      {/* 今天该考的模拟考试 */}
      <TodayExams
        tasks={data?.examTasks ?? []}
        onStart={(task) => onNavigate?.('exam-practice', { examId: task.examId, planId: task.planId, returnTo: 'home' })}
        onOpenPlan={handlePlanClick}
      />

      {/* 数据加载错误：按数据源列出，可重试 */}
      {errors.length > 0 && (
        <PageError
          title="首页有部分内容没能加载"
          message={
            <ul className="list-inside list-disc">
              {errors.map((e) => <li key={e}>{e}</li>)}
            </ul>
          }
          onRetry={refresh}
        />
      )}

      {/* 我的学习计划 */}
      <section className="flex flex-col gap-3">
        <SectionHeader title="我的学习计划" onViewAll={() => onNavigate?.('plans')} />
        <div className="flex flex-col gap-3">
          {loading ? (
            [0, 1].map((i) => <Skeleton key={i} className="h-24 rounded-xl" />)
          ) : studyPlans.length > 0 ? (
            studyPlans.map((plan) => (
              <PlanSummaryCard
                key={plan.id}
                plan={plan}
                onOpen={handlePlanClick}
                onAction={handleStudyStart}
                todaySchedule={todaySchedules.find((t) => t.plan_id === plan.id)}
                todayPassages={passageTasks.filter((t) => t.planId === plan.id)}
              />
            ))
          ) : (
            <EmptyState
              className="col-span-full"
              actionIcon={<Plus />}
              icon={<CalendarPlus />}
              title="还没有学习计划"
              action="新建学习计划"
              onAction={openCreatePlan}
            />
          )}
        </div>
      </section>

      {/* 学习统计：左 4 个指标，右 学习热力图 */}
      <section className="flex flex-col gap-3">
        <SectionHeader title="学习统计" />
        <div className="grid grid-cols-[minmax(0,2fr)_minmax(0,3fr)] gap-3">
          <div className="grid grid-cols-2 gap-3">
            {stats.map((s) => (
              <MetricCard key={s.label} {...s} loading={loading} />
            ))}
          </div>
          <LearningHeatmap activity={activity} loading={loading} />
        </div>
      </section>

      {/* 未完成练习提醒 */}
      <IncompletePracticeModal
        isOpen={showIncompleteModal}
        sessions={incompleteSessions}
        onContinue={handleContinuePractice}
        onDiscard={handleDiscardPractice}
        onClose={() => setShowIncompleteModal(false)}
      />
    </div>
  );
};
