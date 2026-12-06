import React, { useEffect, useMemo, useRef, useState } from 'react';
import { AlertTriangle, GraduationCap, Loader2, RotateCcw, RotateCw } from 'lucide-react';
import { AiTeacherPanel } from '@/components/AiTeacher';
import { examAttemptChatId } from '@/services/wordExplanationService';
import { PracticeFrame } from '@/components/PracticeFrame';
import { PracticeResultCard } from '@/components/PracticeResultCard';
import { InlineError } from '@/components/InlineError';
import { activeJobFor, jobErrorText } from '@/components/Jobs';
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
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table';
import { useJob, useJobs } from '@/hooks/useJobs';
import { examService } from '@/services/examService';
import { formatDateTime, formatDuration } from '@/utils/datetime';
import { attemptPercent, attemptPercentText, attemptScoreText, showSkillBadge } from '@/utils/examDisplay';
import { gradeOf } from '@/utils/practiceGrade';
import { cn } from '@/lib/utils';
import { SKILL_LABEL, type ExamAttempt, type ExamAttemptBrief, type ExamPaper } from '@/types/exam';
import { ExamSheet, type ExamCellState, type ExamSheetSection } from './ExamSheet';
import { itemDomId } from './ItemViews';
import { ReviewGroup } from './ReviewGroup';
import { completedAttempts, formatScore, numberItems, scoreState } from './paper';

/** 评分中每隔多久刷新一次 */
const POLL_MS = 3000;

export interface ExamReportProps {
  /** 试卷（逐题回看用）；读不到时只显示成绩 */
  paper: ExamPaper | null;
  paperError: string | null;
  attempt: ExamAttempt;
  onAttemptChange: (attempt: ExamAttempt) => void;
  /** 再考一次 */
  onRetake: () => Promise<void>;
  onBack: () => void;
  backLabel: string;
}

/**
 * 交卷之后：
 * - 写作 / 口语还在评（status submitted）：只显示「正在评分」，不出分、不给回看和其他操作；评完自动出成绩。
 *   这时要离开先确认（评分在后台接着做，成绩记在「成绩记录」里）。
 * - 出了分：顶部是和其他练习一样的结果卡片（等级、得分 / 满分、正确率、用时；再考一次、完成），
 *   下面是各部分得分、和前几次对比、逐题回看（作答、对错、标准答案与解析、写作口语的评语与录音）。评分出错可以重新评分。
 */
export const ExamReport: React.FC<ExamReportProps> = ({ paper, paperError, attempt, onAttemptChange, onRetake, onBack, backLabel }) => {
  const mainRef = useRef<HTMLElement>(null);
  const changeRef = useRef(onAttemptChange);
  changeRef.current = onAttemptChange;

  // ---------- 评分 ----------
  const jobs = useJobs();
  const gradingJob = activeJobFor(jobs, ['exam_grade'], 'attemptId', attempt.id);
  const [regradeJobId, setRegradeJobId] = useState<string | null>(null);
  const regradeJob = useJob(regradeJobId);
  const [regrading, setRegrading] = useState(false);
  const [regradeError, setRegradeError] = useState<string | null>(null);
  const grading = attempt.status === 'submitted' || Boolean(gradingJob) || regradeJobId != null;

  useEffect(() => {
    if (!grading) return;
    const t = window.setInterval(() => {
      void examService.getAttempt(attempt.id).then((r) => {
        if (r.success) changeRef.current(r.data);
      });
    }, POLL_MS);
    return () => window.clearInterval(t);
  }, [grading, attempt.id]);

  // 重新评分的任务结束：取一次最新成绩；任务本身失败时说出原因
  const regradeStatus = regradeJob?.status;
  useEffect(() => {
    if (!regradeJob || regradeStatus === 'queued' || regradeStatus === 'running') return;
    setRegradeJobId(null);
    if (regradeStatus === 'failed') setRegradeError(jobErrorText(regradeJob));
    void examService.getAttempt(attempt.id).then((r) => {
      if (r.success) changeRef.current(r.data);
    });
  }, [regradeStatus, regradeJob, attempt.id]);

  const regrade = async () => {
    setRegrading(true);
    setRegradeError(null);
    const r = await examService.regradeAttempt(attempt.id);
    setRegrading(false);
    if (r.success) setRegradeJobId(r.data);
    else setRegradeError(r.error);
  };

  // 交了卷却没有评分任务在跑（应用重启过、任务丢了）：过几秒还没有就给「重新评分」，不让页面一直停在评分中
  const [noJob, setNoJob] = useState(false);
  const orphan = attempt.status === 'submitted' && !gradingJob && regradeJobId == null;
  useEffect(() => {
    if (!orphan) return setNoJob(false);
    const t = window.setTimeout(() => setNoJob(true), 6000);
    return () => window.clearTimeout(t);
  }, [orphan]);

  /** AI 老师点评这次考试的面板（成绩出了才有按钮） */
  const [teacherOpen, setTeacherOpen] = useState(false);

  // 评分中离开：先确认
  const [leaveConfirm, setLeaveConfirm] = useState(false);
  const requestBack = () => (grading ? setLeaveConfirm(true) : onBack());

  // ---------- 和前几次对比 ----------
  const [history, setHistory] = useState<ExamAttemptBrief[]>([]);
  useEffect(() => {
    // 次要数据：读不到就不显示对比
    void examService.getAttempts(attempt.examId).then((r) => {
      if (r.success) setHistory(completedAttempts(r.data));
    });
  }, [attempt.examId, attempt.status]);

  // ---------- 再考一次 ----------
  const [retaking, setRetaking] = useState(false);
  const retake = async () => {
    setRetaking(true);
    await onRetake();
    setRetaking(false);
  };

  // ---------- 逐题 ----------
  const numbers = useMemo(() => (paper ? numberItems(paper.sections) : new Map<number, string>()), [paper]);
  const responses = useMemo(() => new Map(attempt.responses.map((r) => [r.itemId, r])), [attempt.responses]);
  const answers = useMemo(() => new Map(attempt.answers.map((a) => [a.itemId, a])), [attempt.answers]);

  const frame = (content: React.ReactNode) => (
    <PracticeFrame
      onExit={requestBack}
      exitLabel={backLabel}
      mainRef={mainRef}
      center={
        <div className="flex min-w-0 items-center gap-2 text-sm">
          <span className="truncate font-medium">{paper?.title ?? '模拟考试'}</span>
          <span className="shrink-0 text-muted-foreground">· {grading ? '评分中' : '成绩'}</span>
        </div>
      }
    >
      {content}
      <AlertDialog open={leaveConfirm} onOpenChange={setLeaveConfirm}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>还在评分，现在离开？</AlertDialogTitle>
            <AlertDialogDescription>评分会在后台接着做，评完后在这份试卷的「成绩记录」里看成绩。</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>等评完</AlertDialogCancel>
            <AlertDialogAction onClick={onBack}>离开</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </PracticeFrame>
  );

  // ---------- 评分中：只显示进度 ----------
  if (grading) {
    // 要等评分的：写作、口语，以及要按意思判的问答题（在阅读、听力部分里）
    const skills = new Set((paper?.sections ?? []).map((s) => s.skill));
    const what = skills.has('writing') && skills.has('speaking') ? '写作和口语' : skills.has('speaking') ? '口语' : skills.has('writing') ? '写作' : '';
    return frame(
      <div className="flex h-full items-center justify-center px-8" role="status">
        {noJob && orphan ? (
          <Card className="w-full max-w-md items-center gap-3 px-8 py-10 text-center">
            <AlertTriangle className="size-8 text-warning" />
            <h1 className="text-lg font-semibold">{what ? `${what}还没有评完` : '还有题没有评完'}</h1>
            {regradeError && <InlineError title="无法重新评分">{regradeError}</InlineError>}
            <Button onClick={() => void regrade()} disabled={regrading}>
              {regrading ? <Loader2 className="animate-spin" /> : <RotateCw />}
              重新评分
            </Button>
          </Card>
        ) : (
          <Card className="w-full max-w-md items-center gap-3 px-8 py-10 text-center">
            <Loader2 className="size-8 animate-spin text-primary" />
            <h1 className="text-lg font-semibold">{what ? `正在评${what}` : '正在评分'}</h1>
            <p className="text-sm text-muted-foreground">评完就出成绩，一般要一两分钟</p>
          </Card>
        )}
      </div>,
    );
  }

  // ---------- 出了分 ----------
  const cellOf = (itemId: number): ExamCellState => {
    const v = responses.get(itemId);
    if (!v) return 'wrong';
    const state = scoreState(v.score, v.maxScore);
    // 成绩出了还没分数的：没评上，按 0 分算
    return state === 'full' ? 'right' : state === 'partial' ? 'partial' : state === 'zero' || attempt.status === 'graded' ? 'wrong' : 'pending';
  };
  const sheetSections: ExamSheetSection[] = (paper?.sections ?? []).map((s) => {
    const score = attempt.sections.find((x) => x.sectionId === s.id);
    return {
      id: s.id,
      title: s.title,
      note: score ? `${formatScore(score.raw)} / ${formatScore(score.full)}` : undefined,
      items: s.groups.flatMap((g) => g.items).map((it) => ({ id: it.id, n: numbers.get(it.id) ?? '', state: cellOf(it.id) })),
    };
  });
  const jump = (_si: number, itemId: number) => document.getElementById(itemDomId(itemId))?.scrollIntoView({ behavior: 'smooth', block: 'center' });

  const percent = attemptPercent(attempt) ?? 0;
  const usedMs = Object.values(attempt.sectionElapsed ?? {}).reduce((sum, v) => sum + v, 0);

  const card = (
    <PracticeResultCard
      grade={gradeOf(percent)}
      title="模拟考试完成"
      notes={[
        attempt.submittedAt ? `${formatDateTime(attempt.submittedAt)} 交卷` : null,
        attempt.gradingError ? (
          <span className="flex flex-wrap items-center gap-2 text-warning" role="alert">
            <AlertTriangle className="size-4" />
            {attempt.gradingError}
            <Button variant="outline" size="sm" className="h-7 text-foreground" onClick={() => void regrade()} disabled={regrading}>
              {regrading ? <Loader2 className="animate-spin" /> : <RotateCw />}
              重新评分
            </Button>
          </span>
        ) : null,
        regradeError ? <span className="text-destructive">无法重新评分：{regradeError}</span> : null,
      ]}
      metrics={[
        { label: '得分', value: attemptScoreText(attempt).replace(' 分', '') },
        { label: '正确率', value: attemptPercentText(attempt) },
        ...(usedMs > 0 ? [{ label: '用时', value: formatDuration(usedMs) }] : []),
      ]}
      tools={
        <>
          <Button variant="outline" size="sm" onClick={() => setTeacherOpen(true)}>
            <GraduationCap />
            AI 老师点评
          </Button>
          <Button variant="outline" size="sm" onClick={() => void retake()} disabled={retaking || !paper}>
            {retaking ? <Loader2 className="animate-spin" /> : <RotateCcw />}
            再考一次
          </Button>
        </>
      }
      footer={
        <div className="flex justify-end">
          <Button size="lg" onClick={onBack}>
            {backLabel === '返回试卷' ? '完成' : backLabel}
          </Button>
        </div>
      }
    />
  );

  const sectionTable =
    // 各部分得分在右边答题卡上；读不到试卷（没有答题卡）时才列成表
    !paper && attempt.sections.length > 1 ? (
      <Card className="gap-0 p-0">
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead className="pl-6">部分</TableHead>
              <TableHead className="w-28">技能</TableHead>
              <TableHead className="w-32 pr-6 text-right">得分</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {attempt.sections.map((s) => (
              <TableRow key={s.sectionId}>
                <TableCell className="pl-6 font-medium">{s.title}</TableCell>
                <TableCell className="text-muted-foreground">{SKILL_LABEL[s.skill]}</TableCell>
                <TableCell className="pr-6 text-right tabular-nums">
                  {formatScore(s.raw)} / {formatScore(s.full)}
                </TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      </Card>
    ) : null;

  const compare =
    history.length >= 2 ? (
      <Card className="gap-3 px-6 py-5">
        <h2 className="font-semibold select-none">历次成绩</h2>
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead className="w-16">次</TableHead>
              <TableHead>交卷时间</TableHead>
              <TableHead className="w-32 text-right">得分</TableHead>
              <TableHead className="w-20 text-right">正确率</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {history.map((h, i) => {
              const self = h.id === attempt.id;
              return (
                <TableRow key={h.id} className={cn(self && 'bg-accent/50 hover:bg-accent/50')}>
                  <TableCell className="tabular-nums">第 {i + 1} 次</TableCell>
                  <TableCell>
                    <span className="inline-flex items-center gap-2">
                      {formatDateTime(h.submittedAt ?? h.startedAt)}
                      {self && <Badge variant="secondary">这次</Badge>}
                    </span>
                  </TableCell>
                  <TableCell className="text-right tabular-nums">{attemptScoreText(h)}</TableCell>
                  <TableCell className="text-right tabular-nums">{attemptPercentText(h)}</TableCell>
                </TableRow>
              );
            })}
          </TableBody>
        </Table>
      </Card>
    ) : null;

  return frame(
    <div className="mx-auto grid w-full max-w-[1400px] items-start gap-x-6 gap-y-5 px-8 py-6 grid-cols-[minmax(0,1fr)_15rem]">
      <div className="col-span-2">{card}</div>
      <div className={cn('flex min-w-0 flex-col gap-5', !paper && 'col-span-2')}>
        {sectionTable}
        {compare}
        {paper ? (
          paper.sections.map((s) => (
            <section key={s.id} className="flex flex-col gap-4">
              <div className="flex items-center gap-2 pt-2 select-none">
                <h2 className="text-lg font-semibold">{s.title}</h2>
                {showSkillBadge(s.title, SKILL_LABEL[s.skill]) && <Badge variant="secondary">{SKILL_LABEL[s.skill]}</Badge>}
              </div>
              {s.groups.map((g) => (
                <ReviewGroup key={g.id} attemptId={attempt.id} graded={attempt.status === 'graded'} sectionTitle={s.title} group={g} numbers={numbers} responseOf={(id) => responses.get(id)} answerOf={(id) => answers.get(id)} />
              ))}
            </section>
          ))
        ) : (
          <InlineError title="无法逐题回看">{paperError}</InlineError>
        )}
      </div>
      {paper && <ExamSheet sections={sheetSections} onJump={jump} />}
      {teacherOpen && <AiTeacherPanel word={`「${paper?.title ?? '模拟考试'}」`} wordId={examAttemptChatId(attempt.id)} review onClose={() => setTeacherOpen(false)} />}
    </div>,
  );
};
