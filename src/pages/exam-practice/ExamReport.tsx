import React, { useEffect, useMemo, useRef, useState } from 'react';
import { AlertTriangle, ArrowLeft, Loader2, RotateCcw, RotateCw } from 'lucide-react';
import { PracticeFrame } from '@/components/PracticeFrame';
import { InlineError } from '@/components/InlineError';
import { activeJobFor } from '@/components/Jobs';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card } from '@/components/ui/card';
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table';
import { useJob, useJobs } from '@/hooks/useJobs';
import { examService } from '@/services/examService';
import { formatDateTime } from '@/utils/datetime';
import { attemptPercent, attemptScoreText } from '@/utils/examDisplay';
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
 * 成绩报告：成绩（百分制，卷面得分折算）、各部分卷面得分；写作 / 口语评分中每 3 秒刷新，评分出错可以重新评分；和前几次对比；
 * 逐题回看（作答、对错、标准答案与解析、写作口语的评语与录音）。底部「再考一次」「返回」。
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
  const grading = attempt.status === 'submitted' || Boolean(gradingJob);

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
    if (regradeStatus === 'failed') setRegradeError(regradeJob.error?.message ?? '没有评完');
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
  const cellOf = (itemId: number): ExamCellState => {
    const v = responses.get(itemId);
    if (!v) return 'wrong';
    const state = scoreState(v.score, v.maxScore);
    return state === 'full' ? 'right' : state === 'partial' ? 'partial' : state === 'zero' ? 'wrong' : 'pending';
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

  const percent = attemptPercent(attempt);
  const paperTotal = attempt.total ?? paper?.totalScore ?? 0;
  const gradedSkills = new Set((paper?.sections ?? []).map((s) => s.skill));
  const gradingLabel = gradedSkills.has('writing') && !gradedSkills.has('speaking') ? '正在评写作…' : !gradedSkills.has('writing') && gradedSkills.has('speaking') ? '正在评口语…' : '正在评写作和口语…';
  const actions = (
    <div className="flex justify-end gap-2 select-none">
      <Button variant="outline" onClick={onBack}>
        <ArrowLeft />
        {backLabel}
      </Button>
      <Button onClick={() => void retake()} disabled={retaking || !paper}>
        {retaking ? <Loader2 className="animate-spin" /> : <RotateCcw />}
        再考一次
      </Button>
    </div>
  );

  const summary = (
    <Card className="gap-5 px-6 py-5">
      <div className="flex flex-wrap items-end gap-x-10 gap-y-4">
        <div className="space-y-1">
          <div className="text-sm text-muted-foreground select-none">成绩</div>
          <div className="text-3xl font-semibold tabular-nums">
            {percent ?? '—'}
            <span className="text-lg font-normal text-muted-foreground"> 分</span>
          </div>
          {attempt.score != null && paperTotal !== 100 && (
            <div className="text-xs text-muted-foreground select-none">
              卷面 {formatScore(attempt.score)} / {formatScore(paperTotal)} 分，换成百分制
            </div>
          )}
        </div>
        <div className="ml-auto text-sm text-muted-foreground select-none">{attempt.submittedAt ? `${formatDateTime(attempt.submittedAt)} 交卷` : ''}</div>
      </div>

      {grading && (
        <p className="flex items-center gap-2 rounded-lg bg-accent px-3 py-2 text-sm" role="status">
          <Loader2 className="size-4 animate-spin text-primary" />
          {gradingLabel}
        </p>
      )}
      {!grading && attempt.gradingError && (
        <div className="flex flex-wrap items-center gap-2 rounded-lg bg-warning-soft px-3 py-2 text-sm text-warning" role="alert">
          <AlertTriangle className="size-4 shrink-0" />
          <span className="min-w-0 flex-1">{attempt.gradingError}</span>
          <Button variant="outline" size="sm" className="h-7 text-foreground" onClick={() => void regrade()} disabled={regrading}>
            {regrading ? <Loader2 className="animate-spin" /> : <RotateCw />}
            重新评分
          </Button>
        </div>
      )}
      {regradeError && <InlineError title="无法重新评分">{regradeError}</InlineError>}

      {attempt.sections.length > 0 && (
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>部分</TableHead>
              <TableHead className="w-28">技能</TableHead>
              <TableHead className="w-32 text-right">得分</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {attempt.sections.map((s) => (
              <TableRow key={s.sectionId}>
                <TableCell className="font-medium">{s.title}</TableCell>
                <TableCell className="text-muted-foreground">{SKILL_LABEL[s.skill]}</TableCell>
                <TableCell className="text-right tabular-nums">
                  {formatScore(s.raw)} / {formatScore(s.full)}
                </TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      )}
    </Card>
  );

  const compare =
    history.length >= 2 ? (
      <Card className="gap-3 px-6 py-5">
        <h2 className="font-semibold select-none">历次成绩</h2>
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead className="w-16">次</TableHead>
              <TableHead>交卷时间</TableHead>
              <TableHead className="w-32 text-right">成绩</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {history.map((h, i) => {
              const self = h.id === attempt.id;
              return (
                <TableRow key={h.id} className={cn(self && 'bg-accent/50 hover:bg-accent/50')}>
                  <TableCell className="tabular-nums">
                    第 {i + 1} 次
                  </TableCell>
                  <TableCell>
                    <span className="inline-flex items-center gap-2">
                      {formatDateTime(h.submittedAt ?? h.startedAt)}
                      {self && <Badge variant="secondary">这次</Badge>}
                      {h.status === 'submitted' && <span className="text-xs text-muted-foreground">评分中</span>}
                    </span>
                  </TableCell>
                  <TableCell className="text-right tabular-nums">{attemptScoreText(h)}</TableCell>
                </TableRow>
              );
            })}
          </TableBody>
        </Table>
      </Card>
    ) : null;

  return (
    <PracticeFrame
      onExit={onBack}
      exitLabel={backLabel}
      mainRef={mainRef}
      center={
        <div className="flex min-w-0 items-center gap-2 text-sm">
          <span className="truncate font-medium">{paper?.title ?? '模拟考试'}</span>
          <span className="shrink-0 text-muted-foreground">· 成绩</span>
        </div>
      }
    >
      <div className={cn('mx-auto grid w-full max-w-[1400px] items-start gap-x-6 px-8 py-6', paper && 'grid-cols-[minmax(0,1fr)_15rem]')}>
        <div className="flex min-w-0 flex-col gap-5">
          {summary}
          {compare}
          {paper ? (
            paper.sections.map((s) => (
              <section key={s.id} className="flex flex-col gap-4">
                <div className="flex items-center gap-2 pt-2 select-none">
                  <h2 className="text-lg font-semibold">{s.title}</h2>
                  <Badge variant="secondary">{SKILL_LABEL[s.skill]}</Badge>
                </div>
                {s.groups.map((g) => (
                  <ReviewGroup key={g.id} attemptId={attempt.id} group={g} numbers={numbers} responseOf={(id) => responses.get(id)} answerOf={(id) => answers.get(id)} />
                ))}
              </section>
            ))
          ) : (
            <InlineError title="无法逐题回看">{paperError}</InlineError>
          )}
          <div className="pt-2 pb-4">{actions}</div>
        </div>
        {paper && <ExamSheet sections={sheetSections} summary={attempt.score != null ? `${formatScore(attempt.score)} / ${formatScore(attempt.total ?? paper.totalScore)} 分` : ''} onJump={jump} />}
      </div>
    </PracticeFrame>
  );
};
