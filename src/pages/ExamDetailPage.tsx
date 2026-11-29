import React, { useCallback, useEffect, useState } from 'react';
import { CalendarPlus, Copy, Loader2, MoreHorizontal, Pencil, Play, Plus, Sparkles, Trash2 } from 'lucide-react';
import {
  AlertDialog,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Skeleton } from '@/components/ui/skeleton';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { AddExamToPlanDialog } from '@/components/AddExamToPlanDialog';
import { usePageTitle } from '@/components/AppShell/pageTitle';
import { DetailHeader } from '@/components/DetailHeader';
import { useDialogueEntry } from './dialogue/useDialogueEntry';
import { InlineError } from '@/components/InlineError';
import { JobPanel, activeJobFor, jobErrorText } from '@/components/Jobs';
import { TagChips } from '@/components/MaterialToolbar/MaterialToolbar';
import { PageError } from '@/components/PageError';
import { SEND_LABEL, SendIcon, sendToDevice } from '@/components/SendToDevice';
import { useToast } from '@/components/Toast/ToastContainer';
import { useJob, useJobs, useOnJobFinished } from '@/hooks/useJobs';
import { cn } from '@/lib/utils';
import { examService } from '@/services/examService';
import { EXAM_JOB_KINDS, examFacts, examStatusText } from '@/utils/exam';
import { SKILL_LABEL, type ExamDetail } from '@/types/exam';
import type { Job } from '@/types/job';
import type { ExamDetailTab, NavigateFn } from '@/navigation';
import { ExamPaperTab } from './exam-detail/ExamPaperTab';
import { ExamSourceContext, useExamSourcePages } from './exam-practice/ExamFigure';
import { ExamRecordsTab } from './exam-detail/ExamRecordsTab';
import { ExamInfoDialog } from './exam-detail/ExamInfoDialog';
import { useMaterialTitles } from './exam-detail/useMaterialTitles';

export interface ExamDetailPageProps {
  examId: number;
  tab?: ExamDetailTab;
  onNavigate: NavigateFn;
}

/** 进度面板的标题（说在做什么） */
const JOB_TITLE: Record<string, string> = {
  exam_plan: '正在规划试卷',
  exam_generate: '正在出题',
  exam_analyze: '正在分析样卷',
  exam_transcribe: '正在录入原卷',
};

const examIdOf = (job: Job) => (job.link?.params as { examId?: number } | null | undefined)?.examId;

const container = 'mx-auto flex w-full max-w-[1400px] flex-col gap-6 px-8 py-7';

/**
 * 试卷详情：页头（状态、开始考试 / 出题、⋯：编辑信息、重新规划、加入已有的题组、照这份新建、放进计划、发送、删除）
 * → 后台任务进度 → 两个页签：试卷（只有卷面，悬停改题）/ 成绩记录（趋势、每次作答、所在计划）。
 * 重新规划和新建试卷是同一个流程（新建试卷页带 replanExamId）。
 */
export const ExamDetailPage: React.FC<ExamDetailPageProps> = ({ examId, tab: initialTab, onNavigate }) => {
  const toast = useToast();
  const [exam, setExam] = useState<ExamDetail | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [tab, setTab] = useState<ExamDetailTab>(initialTab ?? 'structure');
  const [editing, setEditing] = useState(false);
  const [addingToPlan, setAddingToPlan] = useState(false);
  const [addingSet, setAddingSet] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [deleteError, setDeleteError] = useState<string | null>(null);
  const [starting, setStarting] = useState(false);
  /** 成绩记录页签重新读（放进了计划之后） */
  const [recordsKey, setRecordsKey] = useState(0);
  usePageTitle(exam?.title);
  const titles = useMaterialTitles(exam);
  // 对话练习（D95）：试卷的文章与题目都给老师，聊内容、讲题
  const dialogue = useDialogueEntry('exam', examId, onNavigate, exam && exam.itemCount === 0 ? '这份试卷还没有题目' : null);

  // 这份试卷正在跑的规划 / 出题 / 样卷分析：一份试卷同时只有一个（后端拒绝重复提交）
  const jobs = useJobs();
  const activeJob = activeJobFor(jobs, EXAM_JOB_KINDS, 'examId', examId);
  // 页面开着时由这里提示结果：记住看过的任务，结束后也继续「在看」，全局不再重复提示
  const [watchId, setWatchId] = useState<string | null>(null);
  useEffect(() => {
    if (activeJob) setWatchId(activeJob.id);
  }, [activeJob?.id]);
  useJob(watchId);
  const busy = !!activeJob;
  // 从别处带着页签再次打开（如考完回到成绩记录）
  useEffect(() => {
    if (initialTab) setTab(initialTab);
  }, [initialTab]);

  // 照原卷录入：原卷页面（对照原卷、插图）
  const sourcePages = useExamSourcePages(examId, exam?.origin === 'transcribed');

  /** 有自己考了一半没交卷的（计划外）：页头按钮是「继续考试」 */
  const [hasOpenAttempt, setHasOpenAttempt] = useState(false);
  /** 交过卷：不能重新规划、不能加题（以前的成绩会对不上） */
  const [taken, setTaken] = useState(false);

  const load = useCallback(async () => {
    setError(null);
    const [result, attempts] = await Promise.all([examService.getExam(examId), examService.getAttempts(examId)]);
    if (result.success) setExam(result.data);
    else setError(result.error);
    // 读不到作答时按「开始考试」显示，开始时后端照样会接着没交卷的那次
    setHasOpenAttempt(attempts.success && attempts.data.some((a) => a.status === 'in_progress' && a.planId == null));
    setTaken(attempts.success && attempts.data.some((a) => a.status !== 'in_progress'));
  }, [examId]);

  useEffect(() => {
    void load();
  }, [load]);

  useOnJobFinished((job) => {
    if (!EXAM_JOB_KINDS.includes(job.kind) || examIdOf(job) !== examId) return;
    void load();
    if (job.status === 'failed') {
      const what = { exam_plan: '无法规划试卷', exam_generate: '无法出题', exam_analyze: '无法分析样卷', exam_transcribe: '无法录入原卷' }[job.kind] ?? '没有完成';
      toast.showError(what, jobErrorText(job));
      return;
    }
    if (job.status !== 'succeeded') return;
    if (job.kind === 'exam_plan') {
      toast.showSuccess('已规划试卷结构');
      setTab('structure');
    } else if (job.kind === 'exam_generate') {
      const r = job.result as { ready?: number; failed?: number } | null;
      if (r?.failed) toast.showError(`有 ${r.failed} 组没能出题`, '在「试卷」里看原因，可以重出这一组');
      else toast.showSuccess('已出好题');
    } else if (job.kind === 'exam_analyze') {
      toast.showSuccess('已分析样卷');
    } else if (job.kind === 'exam_transcribe') {
      const r = job.result as { failed?: number } | null;
      if (r?.failed) toast.showError(`有 ${r.failed} 组没录好`, '在「试卷」里看原因，可以重录这一组');
      else toast.showSuccess('已录好');
    }
  });

  const startGeneration = async (groupIds?: number[]) => {
    setStarting(true);
    const result = await examService.startGeneration({ examId, groupIds });
    setStarting(false);
    if (!result.success) toast.showError('无法开始出题', result.error);
  };

  /** 照原卷录入的试卷：重新录入这几组（可以带一句哪里不对）；开始了返回 true */
  const startRetranscribe = async (groupIds: number[], note: string | null = null): Promise<boolean> => {
    setStarting(true);
    const result = await examService.startTranscription({ examId, groupIds, groupNote: note });
    setStarting(false);
    if (!result.success) toast.showError('无法重新录入', result.error);
    return result.success;
  };

  const removeExam = async () => {
    if (!exam) return;
    setDeleting(true);
    setDeleteError(null);
    const result = await examService.deleteExam(exam.id);
    setDeleting(false);
    if (!result.success) {
      setDeleteError(result.error);
      return;
    }
    setConfirmDelete(false);
    toast.showSuccess(`已删除「${exam.title}」`);
    onNavigate('exams');
  };

  if (error) {
    return (
      <div className={container}>
        <PageError title="无法打开试卷" message={error} onRetry={load} back={{ label: '返回试卷库', onClick: () => onNavigate('exams') }} />
      </div>
    );
  }
  if (!exam) {
    return (
      <div className={container}>
        <Skeleton className="h-14 w-96" />
        <Skeleton className="h-9 w-72" />
        <Skeleton className="h-[420px] rounded-xl" />
      </div>
    );
  }

  const ready = exam.status === 'ready';
  const transcribed = exam.origin === 'transcribed';
  const hasStructure = exam.sections.length > 0;
  const meta = [exam.examStyle, exam.skills.length > 0 ? exam.skills.map((s) => SKILL_LABEL[s]).join('、') : null, examFacts(exam)].filter(Boolean).join(' · ');
  const itemCount = exam.itemCount;

  return (
    <div className={container}>
      {dialogue.dialog}
      <DetailHeader
        title={exam.title}
        badges={
          <Badge variant="outline" className={cn('border-transparent', ready ? 'bg-success-soft text-success' : 'bg-secondary text-muted-foreground')}>
            {examStatusText(exam)}
          </Badge>
        }
        description={exam.description}
        meta={meta}
        extra={exam.tags.length > 0 ? <TagChips tags={exam.tags} /> : undefined}
        actions={
          <>
            {dialogue.button}
            {ready ? (
              <Button onClick={() => onNavigate('exam-practice', { examId: exam.id })}>
                <Play />
                {hasOpenAttempt ? '继续考试' : '开始考试'}
              </Button>
            ) : (
              hasStructure &&
              !transcribed && (
                <Button onClick={() => void startGeneration()} disabled={busy || starting}>
                  {starting ? <Loader2 className="animate-spin" /> : <Sparkles />}
                  出题
                </Button>
              )
            )}
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button variant="outline" size="icon" aria-label="更多操作">
                  <MoreHorizontal />
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end">
                {dialogue.menuItem}
                <DropdownMenuItem onSelect={() => setEditing(true)}>
                  <Pencil />
                  编辑信息…
                </DropdownMenuItem>
                {!transcribed && (
                  <>
                    <DropdownMenuItem onSelect={() => onNavigate('create-exam', { replanExamId: exam.id })} disabled={busy || taken} title={taken ? '已经考过：可以用「照这份的结构新建…」另出一份' : undefined}>
                      <Sparkles />
                      重新规划…
                    </DropdownMenuItem>
                    <DropdownMenuItem onSelect={() => setAddingSet(true)} disabled={busy || taken} title={taken ? '已经考过：可以用「照这份的结构新建…」另出一份' : undefined}>
                      <Plus />
                      加入已有的题组…
                    </DropdownMenuItem>
                  </>
                )}
                <DropdownMenuSeparator />
                <DropdownMenuItem onSelect={() => onNavigate('create-exam', { copyFromExamId: exam.id })}>
                  <Copy />
                  照这份的结构新建…
                </DropdownMenuItem>
                <DropdownMenuItem onSelect={() => setAddingToPlan(true)}>
                  <CalendarPlus />
                  放进学习计划…
                </DropdownMenuItem>
                <DropdownMenuItem onSelect={() => sendToDevice({ items: [{ kind: 'exam', id: exam.id }], title: exam.title })}>
                  <SendIcon />
                  {SEND_LABEL}
                </DropdownMenuItem>
                <DropdownMenuSeparator />
                <DropdownMenuItem
                  variant="destructive"
                  onSelect={() => {
                    setDeleteError(null);
                    setConfirmDelete(true);
                  }}
                >
                  <Trash2 />
                  删除试卷…
                </DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>
          </>
        }
      />

      {activeJob && <JobPanel job={activeJob} title={JOB_TITLE[activeJob.kind] ?? '正在处理'} actions={{ stop: true }} />}

      <Tabs value={tab} onValueChange={(v) => setTab(v as ExamDetailTab)} className="gap-4">
        <TabsList>
          <TabsTrigger value="structure" className="gap-1.5 px-3">
            试卷
          </TabsTrigger>
          <TabsTrigger value="records" className="px-3">
            成绩记录
          </TabsTrigger>
        </TabsList>

        <TabsContent value="structure">
          <ExamSourceContext.Provider value={sourcePages}>
            <ExamPaperTab
              exam={exam}
              titles={titles}
              busy={busy || starting}
              sourcePages={sourcePages}
              onChanged={setExam}
              onGenerate={(groupIds) => void startGeneration(groupIds)}
              onRetranscribe={startRetranscribe}
              onPlan={() => onNavigate('create-exam', { replanExamId: exam.id })}
              adding={addingSet}
              onAddingChange={setAddingSet}
            />
          </ExamSourceContext.Provider>
        </TabsContent>
        <TabsContent value="records">
          <ExamRecordsTab examId={exam.id} reloadKey={recordsKey} onNavigate={onNavigate} />
        </TabsContent>
      </Tabs>

      <ExamInfoDialog
        exam={exam}
        open={editing}
        onOpenChange={setEditing}
        onSaved={(next) => {
          setExam(next);
          toast.showSuccess('已保存');
        }}
      />

      <AddExamToPlanDialog open={addingToPlan} onOpenChange={setAddingToPlan} exam={{ id: exam.id, title: exam.title }} onAdded={() => setRecordsKey((k) => k + 1)} />

      <AlertDialog open={confirmDelete} onOpenChange={(o) => !o && !deleting && setConfirmDelete(false)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>删除试卷「{exam.title}」？</AlertDialogTitle>
            <AlertDialogDescription>
              {itemCount > 0 ? `${itemCount} 道题和全部作答记录会一起删掉，不能恢复。` : '全部作答记录会一起删掉，不能恢复。'}
            </AlertDialogDescription>
          </AlertDialogHeader>
          {deleteError && <InlineError title="无法删除试卷">{deleteError}</InlineError>}
          <AlertDialogFooter>
            <AlertDialogCancel disabled={deleting}>取消</AlertDialogCancel>
            <Button variant="destructive" onClick={() => void removeExam()} disabled={deleting}>
              {deleting && <Loader2 className="animate-spin" />}
              删除试卷
            </Button>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
};
