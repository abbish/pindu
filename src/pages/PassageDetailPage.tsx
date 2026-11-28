import React, { useCallback, useEffect, useState } from 'react';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import { DetailHeader } from '@/components/DetailHeader';
import { useActiveTime } from '@/hooks/useActiveTime';
import { BookOpen, BookOpenCheck, ListChecks, Loader2, History, MessagesSquare, MoreHorizontal, Pencil, Play, Sparkles, Trash2, WandSparkles, X } from 'lucide-react';
import { DialogueHistoryDialog } from './dialogue/DialogueHistoryDialog';
import { goTodayStep, todayNextStep } from '@/hooks/usePlanPractice';
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card } from '@/components/ui/card';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Skeleton } from '@/components/ui/skeleton';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { EmptyState } from '@/components/EmptyState/EmptyState';
import { LinkedPlanList, useLinkedPlans } from '@/components/LinkedPlans';
import { PageError } from '@/components/PageError';
import { QuestionSetDialog } from '@/components/QuestionSetDialog';
import { QuestionSetList } from '@/components/QuestionSets';
import { PracticeRecordsDialog, PracticeStatsCard } from '@/components/PracticeHistory';
import { TargetWordsPanel } from './passage-detail/TargetWordsPanel';
import { ReadAloudPanel } from './passage-detail/ReadAloudPanel';
import { ClipStudyPanel } from './passage-detail/ClipStudyPanel';
import { videoService } from '@/services/videoService';
import { MaterialEditDialog } from '@/components/MaterialEditDialog';
import { TagChips } from '@/components/MaterialToolbar/MaterialToolbar';
import { useJobs, useOnJobFinished } from '@/hooks/useJobs';
import { isJobActive } from '@/types/job';
import { jobErrorText } from '@/components/Jobs';
import type { PassageVideo } from '@/types/video';
import { NewWordsCard } from './passage-detail/NewWordsCard';
import { RepickTargetWordsDialog } from './passage-detail/RepickTargetWordsDialog';
import { usePageTitle } from '@/components/AppShell/pageTitle';
import { useToast } from '@/components/Toast/ToastContainer';
import { cn } from '@/lib/utils';
import { passageService } from '@/services/passageService';
import { studyService } from '@/services/studyService';
import { formatDate } from '@/utils/datetime';
import { LEVEL_LABEL, MODE_TAB, MODE_TAB_TITLE, modeOfTab } from '@/utils/passage';
import type { Passage, PassageMode, PlanPassage } from '@/types/passage';
import type { NavigateFn, PassageDetailTab, PassagePracticeReturn, PlanContext } from '../navigation';
import { PASSAGE_STATUS, taskLabel } from '@/components/PlanPassagePicker';
import { SEND_LABEL, SendIcon, sendToDevice } from '@/components/SendToDevice';

export interface PassageDetailPageProps {
  passageId?: number;
  /** 从计划的短文任务打开：显示这项任务（读完了 / 开始练习），返回与删除后回到计划 */
  fromPlan?: PlanContext;
  /** 读完 / 返回回到哪里（默认这个计划的短文页签） */
  returnTo?: PassagePracticeReturn;
  /** 从视频库打开的片段（加载前就按片段显示返回与删除） */
  clip?: boolean;
  onNavigate?: NavigateFn;
  /** 打开时的页签 */
  tab?: PassageDetailTab;
}

const container = 'mx-auto flex w-full max-w-[1400px] flex-col gap-6 px-8 py-7';
/** 侧栏的目标词：点开看单词卡；悬停时右侧出现移除 */
const TargetChip: React.FC<{ word: string; meaning?: string | null; className?: string; onOpen: () => void; onRemove?: () => void }> = ({ word, meaning, className, onOpen, onRemove }) => (
  <span className={cn('group inline-flex items-center rounded-full text-xs hover:ring-1 hover:ring-primary/40', className)}>
    <button type="button" onClick={onOpen} className="rounded-full py-0.5 pl-2 outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50" title={meaning ?? undefined}>
      {word}
      {meaning && <span className="text-muted-foreground"> {meaning}</span>}
    </button>
    {onRemove && (
      <button type="button" onClick={onRemove} aria-label={`移除 ${word}`} className="ml-0.5 rounded-full p-0.5 pr-1.5 text-muted-foreground opacity-0 outline-none group-hover:opacity-100 hover:text-foreground focus-visible:opacity-100">
      <X className="size-3" />
    </button>
    )}
  </span>
);

/**
 * 短文详情：「原文」页签自由阅读（显示翻译、标出目标词、全文 / 逐句朗读）+ 侧栏（目标词、来源、场景）；
 * 「阅读理解」页签管理题组（生成、删除、阅读 / 听力练习）。
 */
export const PassageDetailPage: React.FC<PassageDetailPageProps> = ({ passageId, fromPlan, returnTo, clip: openedAsClip, tab: initialTab, onNavigate }) => {
  const toast = useToast();
  const [passage, setPassage] = useState<Passage | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [tab, setTab] = useState<string>(fromPlan && initialTab && modeOfTab(initialTab) ? 'text' : (initialTab ?? 'text'));
  const [focusWord, setFocusWord] = useState<string | null>(null);
  /** 正在给这篇出题的后台任务（全局任务列表里取：可以同时生成几套，离开再回来也接得上；这个页面开着时由页面提示结果） */
  const jobs = useJobs();
  /** 这种方式（阅读 / 听力）正在生成的题组，按提交顺序 */
  const generatingSets = (mode: PassageMode) =>
    jobs.filter((j) => {
      const params = j.link?.params as { passageId?: number; mode?: PassageMode } | undefined;
      return j.kind === 'question_set' && isJobActive(j) && params?.passageId === passageId && (params?.mode ?? 'reading') === mode;
    });
  useOnJobFinished((job) => {
    if (job.kind !== 'question_set' || (job.link?.params as { passageId?: number } | null)?.passageId !== passageId) return;
    if (job.status === 'succeeded') {
      const r = job.result as { name?: string; count?: number } | null;
      toast.showSuccess(`已生成「${r?.name ?? '题组'}」`, `共 ${r?.count ?? 0} 题`);
      load();
    } else if (job.status === 'failed') {
      toast.showError('无法生成题组', jobErrorText(job));
    }
  });
  /** 视频短片：有就默认打开「视频」页签 */
  const [clip, setClip] = useState<PassageVideo | null>(null);
  /** 视频片段：返回、删除都按片段说，删完回视频库 */
  const isClip = Boolean(openedAsClip) || passage?.origin === 'video';
  /** 从学习计划进来：是在学、完成计划任务，不在这里准备或改动素材（不生成题组、不编辑、不改词汇与译文） */
  const studying = Boolean(fromPlan);
  /** 从计划打开时，跟读评估的结果记进这个计划的发音统计（素材上的自由跟读不记） */
  const sayContext = fromPlan && passageId ? { planId: fromPlan.planId, passageId } : undefined;
  /** 用到这篇的学习计划（「关联计划」页签；在计划里学习时不显示） */
  const { plans: linkedPlans, error: linkedPlansError, reload: reloadLinkedPlans } = useLinkedPlans('passage', studying ? null : passageId);
  const [showGenerate, setShowGenerate] = useState(false);
  /** 打开哪种练习方式的练习记录 */
  const [recordsMode, setRecordsMode] = useState<PassageMode | null>(null);
  /** 生成题组弹窗打开时选中的方式 */
  const [generateMode, setGenerateMode] = useState<PassageMode>('reading');
  const [confirmDelete, setConfirmDelete] = useState(false);
  /** 「编辑…」：标题、难度、场景描述、标签 */
  const [editing, setEditing] = useState(false);
  const [dialogueHistory, setDialogueHistory] = useState(false);
  const [repicking, setRepicking] = useState(false);
  /** 待确认移除的词 */
  const [removing, setRemoving] = useState<string | null>(null);
  usePageTitle(passage?.title);

  // 从计划打开：这篇短文在计划里的任务（状态以后端为准）。一篇可以有几项练习（D68）：显示该做的那一项
  // ——到期没完成的第一项，没有就是下一项没完成的，都完成了是最后一项
  const [planTask, setPlanTask] = useState<PlanPassage | null>(null);
  const [planTaskOrder, setPlanTaskOrder] = useState<{ index: number; total: number } | null>(null);
  const [planActive, setPlanActive] = useState(false);
  const [markingRead, setMarkingRead] = useState(false);
  /** 打开以来的有效时长：「读完了」时记下，算进练习时长 */
  const activeTime = useActiveTime();
  const fromPlanId = fromPlan?.planId;
  useEffect(() => {
    if (!fromPlanId || !passageId) return;
    let stale = false;
    Promise.all([passageService.getPlanPassages(fromPlanId), studyService.getStudyPlan(fromPlanId)]).then(([items, plan]) => {
      if (stale) return;
      if (items.success) {
        const mine = items.data.filter((p) => p.passageId === passageId);
        const task = mine.find((p) => p.status === 'overdue' || p.status === 'due') ?? mine.find((p) => p.status !== 'completed') ?? mine[mine.length - 1] ?? null;
        setPlanTask(task);
        setPlanTaskOrder(task && mine.length > 1 ? { index: mine.indexOf(task) + 1, total: mine.length } : null);
      }
      // 计划暂停 / 结束后不能在计划里练习：任务条只显示状态，不给操作
      if (plan.success) setPlanActive(plan.data.unified_status === 'Pending' || plan.data.unified_status === 'Active');
    });
    return () => {
      stale = true;
    };
  }, [fromPlanId, passageId]);
  /** 回到进来的地方：首页 / 日历，或这个计划的短文页签 */
  const backToPlan = () => {
    if (returnTo === 'home') onNavigate?.('home');
    else if (returnTo === 'calendar') onNavigate?.('calendar');
    else if (fromPlan) onNavigate?.('plan-detail', { planId: fromPlan.planId, tab: 'passages' });
  };

  const markRead = async () => {
    if (!fromPlan || !passageId) return;
    setMarkingRead(true);
    const result = await passageService.completePlanPassageReading(fromPlan.planId, passageId, activeTime());
    setMarkingRead(false);
    if (!result.success) {
      toast.showError('无法标记为已完成', result.error);
      return;
    }
    toast.showSuccess(`已完成「${planTask?.title ?? passage?.title ?? '短文'}」`);
    // 一天的练习连着做（D74）：今天还有就直接进入下一项
    const next = await todayNextStep(fromPlan.planId);
    if (next.step) goTodayStep(next.step, fromPlan.planId, onNavigate, returnTo ?? 'plan-detail');
    // 今天的最后一项：看今天的学习总结（D80）
    else onNavigate?.('today-summary', { planId: fromPlan.planId, returnTo, planName: fromPlan.planName });
  };

  const load = useCallback(async () => {
    if (!passageId) return setError('缺少短文');
    setError(null);
    const result = await passageService.getPassage(passageId);
    if (result.success) setPassage(result.data);
    else setError(result.error);
  }, [passageId]);

  useEffect(() => {
    load();
  }, [load]);


  useEffect(() => {
    if (!passageId) return;
    let stale = false;
    videoService.getPassageVideo(passageId).then((r) => {
      if (stale || !r.success || !r.data) return;
      setClip(r.data);
      // 视频片段默认看视频；指定了页签（如练完回来）时不改
      if (!initialTab) setTab('video');
    });
    return () => {
      stale = true;
    };
  }, [passageId]);

  const startPractice = (setId: number, mode: PassageMode) => {
    onNavigate?.('passage-practice', { setId, mode });
  };

  const removePassage = async () => {
    if (!passage) return;
    const result = await passageService.deletePassage(passage.id);
    setConfirmDelete(false);
    if (result.success) {
      toast.showSuccess(isClip ? '已删除场景片段' : '已删除短文');
      if (fromPlan) backToPlan();
      else if (isClip) onNavigate?.('videos', { tab: 'clips' });
      else onNavigate?.('passages');
    } else {
      toast.showError(isClip ? '无法删除场景片段' : '无法删除短文', result.error);
    }
  };

  if (error) {
    return (
      <div className={container}>
        <PageError title="无法打开短文" message={error} onRetry={load} back={fromPlan ? { label: returnTo === 'home' ? '返回首页' : returnTo === 'calendar' ? '返回日历' : '返回计划', onClick: backToPlan } : openedAsClip ? { label: '返回视频库', onClick: () => onNavigate?.('videos', { tab: 'clips' }) } : { label: '返回短文库', onClick: () => onNavigate?.('passages') }} />
      </div>
    );
  }
  if (!passage) {
    return (
      <div className={container}>
        <Skeleton className="h-14 w-96" />
        <Skeleton className="h-9 w-56" />
        <div className="grid grid-cols-[minmax(0,1fr)_320px] gap-6">
          <Skeleton className="h-[480px] rounded-xl" />
          <Skeleton className="h-64 rounded-xl" />
        </div>
      </div>
    );
  }

  // 导入的材料：指定单词（required）/ 重点词；AI 生成的短文：指定单词 / AI 选词
  // 视频切片与导入的材料一样：原文不是 AI 生成的，重点词由 AI 识别，可以把未收录词加进词汇本
  const imported = passage.origin !== 'generated';
  const required = passage.targetWords.filter((w) => w.required);
  const picked = passage.targetWords.filter((w) => !w.required);
  /** 有还没收录进词汇本的目标词 */
  const hasNewWords = passage.targetWords.some((w) => w.wordId === null);
  /** 读原文时选中的词加成目标词，然后到「目标词」页签看它的单词卡（没收录的会自动生成）；
   * `stay`：留在当前页签（从句子分析面板加入时不打断精读） */
  const addTarget = async (word: string, stay = false, form?: string) => {
    const result = await passageService.addTargetWord(passage.id, word, form);
    if (!result.success) {
      toast.showError('无法加入词汇', result.error);
      return;
    }
    setPassage(result.data);
    toast.showSuccess(`已加入词汇「${result.data.targetWords[result.data.targetWords.length - 1]?.word ?? word}」`);
    if (!stay) openWord(result.data.targetWords[result.data.targetWords.length - 1]?.word ?? word);
  };
  /** 侧栏点目标词：到「目标词」页签看这个词的单词卡 */
  const openWord = (word: string) => {
    setFocusWord(word);
    setTab('words');
  };
  /** 这种方式（阅读 / 听力）的题组 */
  const setsOf = (mode: PassageMode) => passage.questionSets.filter((s) => s.mode === mode);
  const openGenerate = (mode: PassageMode) => {
    setGenerateMode(mode);
    setShowGenerate(true);
  };
  const removeTarget = async (word: string) => {
    setRemoving(null);
    const result = await passageService.removeTargetWord(passage.id, word);
    if (!result.success) {
      toast.showError('无法移除', result.error);
      return;
    }
    setPassage(result.data);
    toast.showSuccess(`已移除「${word}」`);
  };
  /** 改一句的译文；失败时返回原因（留在编辑框里显示） */
  const editTranslation = async (index: number, zh: string): Promise<string | null> => {
    const result = await passageService.updateTranslation(passage.id, index, zh);
    if (!result.success) return result.error;
    setPassage(result.data);
    return null;
  };

  return (
    <div className={container}>
      {/* 头部：标题 / 水平 / 词数 / 时间 + 主操作（生成题组）+ ⋯ */}
      <DialogueHistoryDialog
        open={dialogueHistory}
        onOpenChange={setDialogueHistory}
        kind="passage"
        refId={passage.id}
        onOpenRecord={(dialogueId) => onNavigate?.('dialogue-practice', { kind: 'passage', refId: passage.id, dialogueId })}
      />
      <DetailHeader
        title={passage.title}
        badges={<Badge variant="secondary">{LEVEL_LABEL[passage.level] ?? passage.level}</Badge>}
        description={passage.scene}
        meta={
          <>
            {passage.origin === 'imported' && `导入${passage.sourceLabel ? `（${passage.sourceLabel}）` : ''} · `}
            {passage.origin === 'video' && `视频${passage.sourceLabel ? `（${passage.sourceLabel}）` : ''} · `}
            {passage.wordCount} 词 · {passage.sentences.length} 句 · {passage.origin === 'generated' ? '创建于' : '导入于'} {formatDate(passage.createdAt)}
          </>
        }
        extra={passage.tags.length > 0 ? <TagChips tags={passage.tags} /> : undefined}
        actions={
        !studying ? (
        <>
          {/* 对话练习（D92）：用这篇的词汇跟 AI 老师对话 */}
          <Button
            variant="outline"
            disabled={passage.targetWords.length === 0}
            title={passage.targetWords.length === 0 ? '先在「词汇」里加几个要学的词' : '用这篇的词汇跟 AI 老师对话'}
            onClick={() => onNavigate?.('dialogue-practice', { kind: 'passage', refId: passage.id })}
          >
            <MessagesSquare />
            对话练习
          </Button>
          <Button onClick={() => openGenerate(modeOfTab(tab) ?? 'reading')}>
            <Sparkles />
            生成题组
          </Button>
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button variant="outline" size="icon" aria-label="更多操作">
                <MoreHorizontal />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              <DropdownMenuItem onSelect={() => setEditing(true)}>
                <Pencil />
                编辑…
              </DropdownMenuItem>
              <DropdownMenuItem onSelect={() => setDialogueHistory(true)}>
                <History />
                对话练习记录…
              </DropdownMenuItem>
              <DropdownMenuItem onSelect={() => setRepicking(true)}>
                <WandSparkles />
                重新挑选词汇…
              </DropdownMenuItem>
              <DropdownMenuItem onSelect={() => sendToDevice({ items: [{ kind: isClip ? 'clip' : 'passage', id: passage.id }], title: passage.title })}>
                <SendIcon />
                {SEND_LABEL}
              </DropdownMenuItem>
              <DropdownMenuSeparator />
              <DropdownMenuItem variant="destructive" onSelect={() => setConfirmDelete(true)}>
                <Trash2 />
                {isClip ? '删除场景片段…' : '删除短文…'}
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        </>
        ) : undefined
        }
      />

      {/* 从计划打开：这篇短文在计划里的任务 */}
      {fromPlan && planTask && (
        <Card className="flex-row items-center gap-3 px-5 py-3">
          <ListChecks className="size-4 shrink-0 text-muted-foreground" />
          <div className="min-w-0 flex-1 text-sm">
            <span className="font-medium">{fromPlan.planName}</span>
            <span className="text-muted-foreground">
              {' '}
              · {formatDate(planTask.scheduledDate)} · {taskLabel(planTask.setName, planTask.setId, planTask.mode, planTask.isVideo, planTask.awaitingSet)}
              {planTaskOrder && ` · 第 ${planTaskOrder.index} / ${planTaskOrder.total} 项`}
            </span>
          </div>
          <Badge variant="outline" className={cn('border-transparent font-normal', PASSAGE_STATUS[planTask.status].className)}>
            {PASSAGE_STATUS[planTask.status].label}
          </Badge>
          {planActive && planTask.setId !== null && planTask.status !== 'upcoming' && (
            <Button
              size="sm"
              variant={planTask.status === 'completed' ? 'outline' : 'default'}
              onClick={() =>
                planTask.setId !== null &&
                onNavigate?.('passage-practice', { setId: planTask.setId, mode: planTask.mode, planId: fromPlan.planId, returnTo: returnTo ?? 'plan-detail' })
              }
            >
              <Play />
              {planTask.status === 'completed' ? '再练一次' : '开始练习'}
            </Button>
          )}
          {planActive && planTask.setId === null && !planTask.awaitingSet && (planTask.status === 'due' || planTask.status === 'overdue') && (
            <Button size="sm" onClick={markRead} disabled={markingRead}>
              {markingRead ? <Loader2 className="animate-spin" /> : <BookOpenCheck />}
              {planTask.isVideo ? '标记为已看' : '标记为已读'}
            </Button>
          )}
        </Card>
      )}

      <Tabs value={tab} onValueChange={setTab} className="gap-4">
        <TabsList>
          {clip && (
            <TabsTrigger value="video" className="px-3">
              视频
            </TabsTrigger>
          )}
          <TabsTrigger value="text" className="px-3">
            原文
          </TabsTrigger>
          <TabsTrigger value="words" className="gap-1.5 px-3">
            词汇<span className="text-xs text-muted-foreground tabular-nums">{passage.targetWords.length}</span>
          </TabsTrigger>
          {/* 计划里练哪套题由任务定（任务卡上开始练习），不在这里挑题组 */}
          {!studying && (
            <>
          {/* 三种题组合成一个页签（D83：页签不超过 5 个），里面按阅读理解 / 听力练习 / 词汇理解切换 */}
          <TabsTrigger value={modeOfTab(tab) ? tab : 'sets'} className="gap-1.5 px-3">
            题组<span className="text-xs text-muted-foreground tabular-nums">{passage.questionSets.length}</span>
          </TabsTrigger>
          <TabsTrigger value="plans" className="gap-1.5 px-3">
            关联计划{linkedPlans && <span className="text-xs text-muted-foreground tabular-nums">{linkedPlans.length}</span>}
          </TabsTrigger>
            </>
          )}
        </TabsList>

        {clip && (
          <TabsContent value="video">
            <ClipStudyPanel video={clip} sentences={passage.sentences} passage={passage} onAddTarget={studying ? undefined : addTarget} onOpenWord={openWord} onEditTranslation={studying ? undefined : editTranslation} pronunciationContext={sayContext} />
          </TabsContent>
        )}

        <TabsContent value="text">
          <div className="grid grid-cols-[minmax(0,1fr)_320px] items-start gap-6">
            <ReadAloudPanel passage={passage} clip={clip} onAddTarget={studying ? undefined : addTarget} onOpenWord={openWord} onEditTranslation={studying ? undefined : editTranslation} pronunciationContext={sayContext} />

            <aside className="flex flex-col gap-4">
              <Card className="gap-3 px-5 py-4">
                <h2 className="text-sm font-semibold">词汇</h2>
                {passage.targetWords.length === 0 && <p className="text-xs text-muted-foreground">还没有词汇</p>}
                {required.length > 0 && (
                  <div className="space-y-1.5">
                    <div className="text-xs text-muted-foreground">指定单词</div>
                    <div className="flex flex-wrap gap-1">
                      {required.map((w) => (
                        <TargetChip key={w.word} word={w.word} className="bg-accent text-accent-foreground" onOpen={() => openWord(w.word)} onRemove={studying ? undefined : () => setRemoving(w.word)} />
                      ))}
                    </div>
                  </div>
                )}
                {picked.length > 0 && (
                  <div className="space-y-1.5">
                    <div className="text-xs text-muted-foreground">{imported ? '重点词' : 'AI 选词'}</div>
                    <div className="flex flex-wrap gap-1">
                      {picked.map((w) => (
                        <TargetChip key={w.word} word={w.word} meaning={w.meaning} className="bg-muted" onOpen={() => openWord(w.word)} onRemove={studying ? undefined : () => setRemoving(w.word)} />
                      ))}
                    </div>
                  </div>
                )}
              </Card>
              {hasNewWords && !studying && <NewWordsCard passageId={passage.id} targetWords={passage.targetWords} sourceLabel={passage.sourceLabel} onAdded={load} onOpenBook={(id) => onNavigate?.('wordbook-detail', { id })} />}
            </aside>
          </div>
        </TabsContent>

        <TabsContent value="words">
          {passage.targetWords.length === 0 ? (
            <EmptyState icon={<BookOpen />} title="还没有词汇">
              {!studying && (
                <Button onClick={() => setRepicking(true)}>
                  <WandSparkles />
                  挑选词汇
                </Button>
              )}
            </EmptyState>
          ) : (
          <TargetWordsPanel
            passage={passage}
            focusWord={focusWord}
            onRemove={studying ? undefined : setRemoving}
            onOpenPassage={(passageId, isClip) => onNavigate?.('passage-detail', { passageId, clip: isClip || undefined })}
            footer={hasNewWords && !studying && <NewWordsCard passageId={passage.id} targetWords={passage.targetWords} sourceLabel={passage.sourceLabel ?? passage.title} onAdded={load} onOpenBook={(id) => onNavigate?.('wordbook-detail', { id })} />}
          />
          )}
        </TabsContent>

        {!studying && (['reading', 'listening', 'vocab'] as const).map((mode) => (
          <TabsContent key={mode} value={MODE_TAB[mode]} className="space-y-4">
            <ToggleGroup type="single" value={MODE_TAB[mode]} onValueChange={(v) => v && setTab(v)} className="w-fit rounded-lg bg-muted p-0.5" aria-label="题组类型">
              {(['reading', 'listening', 'vocab'] as const).map((m) => (
                <ToggleGroupItem key={m} value={MODE_TAB[m]} className="h-8 gap-1.5 rounded-md px-3 data-[state=on]:bg-background data-[state=on]:shadow-sm">
                  {MODE_TAB_TITLE[m]}
                  <span className="text-xs text-muted-foreground tabular-nums">{setsOf(m).length}</span>
                </ToggleGroupItem>
              ))}
            </ToggleGroup>
            <PracticeStatsCard query={{ passageId: passage.id, mode }} refreshKey={passage} onOpenRecords={() => setRecordsMode(mode)} />
            <QuestionSetList
              mode={mode}
              sets={setsOf(mode)}
              pending={generatingSets(mode)}
              emptyTitle={`还没有${MODE_TAB_TITLE[mode]}题组`}
              emptyDescription={mode === 'vocab' ? (passage.targetWords.length === 0 ? '先在「词汇」里加上要练的词' : '全英文练习这些词在语境里的意思，交卷后再看中文') : undefined}
              onGenerate={() => openGenerate(mode)}
              onStart={(setId) => startPractice(setId, mode)}
              onChanged={() => void load()}
              onNavigate={onNavigate}
            />
          </TabsContent>
        ))}

        {!studying && (
          <TabsContent value="plans">
            <LinkedPlanList
              plans={linkedPlans}
              error={linkedPlansError}
              onRetry={reloadLinkedPlans}
              emptyTitle={isClip ? '还没有学习计划用到这个场景片段' : '还没有学习计划用到这篇短文'}
              onOpen={(planId) => onNavigate?.('plan-detail', { planId })}
            />
          </TabsContent>
        )}
      </Tabs>

      {passage && (
        <PracticeRecordsDialog
          open={recordsMode !== null}
          onOpenChange={(o) => !o && setRecordsMode(null)}
          title={`${recordsMode ? MODE_TAB_TITLE[recordsMode] : ''}的练习记录`}
          query={{ passageId: passage.id, mode: recordsMode ?? undefined }}
          onNavigate={onNavigate}
        />
      )}

      <QuestionSetDialog
        isOpen={showGenerate}
        onClose={() => setShowGenerate(false)}
        passageId={passage.id}
        level={passage.level}
        mode={generateMode}
        existingSets={{
          reading: setsOf('reading').length + generatingSets('reading').length,
          listening: setsOf('listening').length + generatingSets('listening').length,
          vocab: setsOf('vocab').length + generatingSets('vocab').length,
        }}
        vocabReady={passage.targetWords.length > 0}
        onStarted={(_jobId, mode) => {
          // 到生成的那一类题组的页签看进度
          setTab(MODE_TAB[mode]);
        }}
      />

      <RepickTargetWordsDialog
        passage={passage}
        open={repicking}
        onOpenChange={setRepicking}
        onSaved={(p) => {
          setPassage(p);
          toast.showSuccess(`已换成 ${p.targetWords.length} 个词汇`);
        }}
      />

      <AlertDialog open={removing !== null} onOpenChange={(o) => !o && setRemoving(null)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>从这篇短文的词汇里移除「{removing}」？</AlertDialogTitle>
            <AlertDialogDescription>词汇本里的单词和学习记录不受影响。</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>取消</AlertDialogCancel>
            <AlertDialogAction onClick={() => removing && void removeTarget(removing)}>移除</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      <MaterialEditDialog
        target={editing ? { kind: 'passage', id: passage.id, title: passage.title, level: passage.level, scene: passage.scene, tags: passage.tags, isClip } : null}
        onClose={() => setEditing(false)}
        onSaved={() => void load()}
      />

      <AlertDialog open={confirmDelete} onOpenChange={setConfirmDelete}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>
              {isClip ? '删除场景片段' : '删除短文'}「{passage.title}」？
            </AlertDialogTitle>
            <AlertDialogDescription>
              {isClip
                ? `将同时删除这个场景片段的视频、${passage.questionSets.length} 个题组与练习记录；原始视频不受影响。`
                : `将同时删除 ${passage.questionSets.length} 个题组与练习记录；词汇本与学习计划不受影响。`}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>取消</AlertDialogCancel>
            <AlertDialogAction variant="destructive" onClick={removePassage}>
              {isClip ? '删除场景片段' : '删除短文'}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

    </div>
  );
};
