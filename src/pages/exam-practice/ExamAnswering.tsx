import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { ChevronLeft, ChevronRight, Clock, Loader2, Lock } from 'lucide-react';
import { PracticeFrame } from '@/components/PracticeFrame';
import { InlineError } from '@/components/InlineError';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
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
import { useToast } from '@/components/Toast/ToastContainer';
import { examService } from '@/services/examService';
import { formatDuration } from '@/utils/datetime';
import { formatExamDuration } from '@/utils/exam';
import { sectionNote } from '@/utils/examDisplay';
import { ExamMarkdown } from './ExamMarkdown';
import { cn } from '@/lib/utils';
import { SKILL_LABEL, type ExamAttempt, type ExamPaper, type ItemResponse } from '@/types/exam';
import { ExamSheet, type ExamSheetSection } from './ExamSheet';
import { GroupView } from './GroupView';
import { itemDomId } from './ItemViews';
import { ListeningBar } from './ListeningBar';
import { useExamTimer } from './useExamTimer';
import { clusterGroups, isAnswered, isTimeUp, nextOpenSection, numberItems, remainingMs, startSection } from './paper';

/** 作答变化后多久保存 */
const SAVE_DEBOUNCE_MS = 1500;
/** 每隔多久保存一次用时 */
const SAVE_ELAPSED_MS = 15_000;

export interface ExamAnsweringProps {
  paper: ExamPaper;
  attempt: ExamAttempt;
  /** 交卷成功（拿到判过分的作答） */
  onSubmitted: (attempt: ExamAttempt) => void;
  /** 退出（作答已保存） */
  onExit: () => void;
  exitLabel: string;
}

/**
 * 模拟考试的作答：一次一个部分（说明 → 各组题），右边答题卡；顶栏中间是试卷名与当前部分，右边是这一部分的剩余时间
 * （不限时显示已用时间）。作答变化 1.5 秒后保存，另外每 15 秒、换部分、退出时保存用时，退出不丢东西。
 * 限时的部分时间到了就只能看、进入下一部分；最后一部分时间到了先确认再交卷。
 */
export const ExamAnswering: React.FC<ExamAnsweringProps> = ({ paper, attempt, onSubmitted, onExit, exitLabel }) => {
  const toast = useToast();
  const sections = paper.sections;
  const numbers = useMemo(() => numberItems(sections), [sections]);
  const allItems = useMemo(() => sections.flatMap((s, si) => s.groups.flatMap((g) => g.items.map((it) => ({ id: it.id, sectionIndex: si })))), [sections]);

  const [responses, setResponses] = useState<Record<number, ItemResponse | undefined>>(() => Object.fromEntries(attempt.responses.map((r) => [r.itemId, r.response])));
  const responsesRef = useRef(responses);
  responsesRef.current = responses;
  const [sectionIndex, setSectionIndex] = useState(() => startSection(sections, attempt.sectionElapsed, attempt.currentSection));
  const section = sections[sectionIndex] ?? sections[0];
  const sectionIdRef = useRef(section?.id ?? null);
  sectionIdRef.current = section?.id ?? null;
  // elapsedOf / snapshot 引用稳定，可以放进依赖
  const { elapsedOf, snapshot } = useExamTimer(attempt.sectionElapsed, section?.id ?? null);

  // ---------- 保存 ----------
  const dirty = useRef(new Set<number>());
  /** 交卷后 / 退出后不再保存 */
  const closed = useRef(false);
  const chain = useRef<Promise<boolean>>(Promise.resolve(true));
  const save = useCallback((): Promise<boolean> => {
    const run = async () => {
      if (closed.current) return true;
      const ids = [...dirty.current];
      dirty.current.clear();
      const r = await examService.saveResponses({
        attemptId: attempt.id,
        responses: ids.map((itemId) => ({ itemId, response: responsesRef.current[itemId] ?? null })),
        sectionElapsed: snapshot(),
        currentSection: sectionIdRef.current,
      });
      if (!r.success) {
        ids.forEach((id) => dirty.current.add(id));
        toast.showToast({ type: 'error', title: '无法保存作答', message: r.error, id: 'exam-save' });
        return false;
      }
      return true;
    };
    chain.current = chain.current.then(run, run);
    return chain.current;
  }, [attempt.id, snapshot, toast]);

  const debounce = useRef<number | undefined>(undefined);
  const setResponse = useCallback(
    (itemId: number, response: ItemResponse | null) => {
      setResponses((prev) => ({ ...prev, [itemId]: response ?? undefined }));
      // 口头作答的录音由 saveRecording 记进作答，不用再保存
      if (response?.prototype === 'speak') return;
      dirty.current.add(itemId);
      window.clearTimeout(debounce.current);
      debounce.current = window.setTimeout(() => void save(), SAVE_DEBOUNCE_MS);
    },
    [save],
  );

  // 每 15 秒存一次用时；离开页面时存最后一次
  useEffect(() => {
    const t = window.setInterval(() => void save(), SAVE_ELAPSED_MS);
    return () => {
      window.clearInterval(t);
      window.clearTimeout(debounce.current);
      void save();
    };
  }, [save]);

  // 换部分：保存、回到顶部、要跳到的题滚过去
  const mainRef = useRef<HTMLElement>(null);
  const pendingJump = useRef<number | null>(null);
  const firstSection = useRef(true);
  useEffect(() => {
    if (firstSection.current) {
      firstSection.current = false;
      return;
    }
    void save();
    const target = pendingJump.current;
    pendingJump.current = null;
    if (target != null) document.getElementById(itemDomId(target))?.scrollIntoView({ block: 'center' });
    else mainRef.current?.scrollTo({ top: 0 });
  }, [sectionIndex, save]);

  const jump = (si: number, itemId: number) => {
    if (si === sectionIndex) {
      document.getElementById(itemDomId(itemId))?.scrollIntoView({ behavior: 'smooth', block: 'center' });
      return;
    }
    pendingJump.current = itemId;
    setSectionIndex(si);
  };

  // ---------- 口头作答占用 ----------
  const [speakBusy, setSpeakBusy] = useState<number | null>(null);
  const onSpeakBusyChange = useCallback((itemId: number, busy: boolean) => setSpeakBusy((cur) => (busy ? itemId : cur === itemId ? null : cur)), []);

  // ---------- 计时 ----------
  const elapsed = section ? elapsedOf(section.id) : 0;
  const remaining = section ? remainingMs(section.timeLimitSec, elapsed) : null;
  const sectionTimeUp = remaining === 0;
  /** 已经处理过「时间到」的部分：打开时就用完的不再提示 */
  const timeUpHandled = useRef(new Set(sections.filter((s) => isTimeUp(s, attempt.sectionElapsed[String(s.id)] ?? 0)).map((s) => s.id)));
  const [timeUpConfirm, setTimeUpConfirm] = useState(false);
  useEffect(() => {
    // 正在录音（录到作答时间上限会自己停）：等这段录完、存好再换部分，免得丢录音
    if (!sectionTimeUp || !section || timeUpHandled.current.has(section.id) || speakBusy != null) return;
    timeUpHandled.current.add(section.id);
    const next = nextOpenSection(sections, elapsedOf, sectionIndex);
    if (next != null) {
      toast.showInfo(`「${section.title}」时间到了`, `已进入「${sections[next].title}」`);
      setSectionIndex(next);
    } else setTimeUpConfirm(true);
  }, [sectionTimeUp, section, sections, sectionIndex, elapsedOf, toast, speakBusy]);


  // ---------- 听力播放次数（只记在内存） ----------
  const [playsUsed, setPlaysUsed] = useState<Record<number, number>>({});

  // ---------- 交卷 ----------
  const answered = allItems.filter((it) => isAnswered(responses[it.id])).length;
  const total = allItems.length;
  const [confirmSubmit, setConfirmSubmit] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<{ title: string; message: string } | null>(null);
  const submit = async () => {
    setConfirmSubmit(false);
    setTimeUpConfirm(false);
    setSubmitting(true);
    setSubmitError(null);
    window.clearTimeout(debounce.current);
    if (!(await save())) {
      setSubmitting(false);
      setSubmitError({ title: '无法交卷', message: '作答还没保存上，请稍后再试' });
      return;
    }
    closed.current = true;
    const r = await examService.submitAttempt(attempt.id);
    if (!r.success) {
      closed.current = false;
      setSubmitting(false);
      setSubmitError({ title: '无法交卷', message: r.error });
      return;
    }
    onSubmitted(r.data);
  };
  const requestSubmit = () => (answered < total ? setConfirmSubmit(true) : void submit());

  // ---------- 退出 ----------
  const [exiting, setExiting] = useState(false);
  const exitFailed = useRef(false);
  const exit = async () => {
    if (exiting) return;
    window.clearTimeout(debounce.current);
    // 上次没存上：再点一次就直接退出
    if (!exitFailed.current) {
      setExiting(true);
      const ok = await save();
      setExiting(false);
      if (!ok) {
        exitFailed.current = true;
        return;
      }
    }
    closed.current = true;
    onExit();
  };

  if (!section) return null;
  const blocks = clusterGroups(section.groups);
  const listening = section.skill === 'listening';
  const sheetSections: ExamSheetSection[] = sections.map((s, si) => {
    const up = isTimeUp(s, elapsedOf(s.id));
    const items = s.groups.flatMap((g) => g.items).map((it) => ({ id: it.id, n: numbers.get(it.id) ?? '', state: isAnswered(responses[it.id]) ? ('done' as const) : up ? ('locked' as const) : ('todo' as const) }));
    return { id: s.id, title: s.title, current: si === sectionIndex, note: up ? '时间到' : undefined, items };
  });
  const unanswered = total - answered;
  const warn = remaining != null && remaining < 60_000 ? 'text-destructive' : remaining != null && remaining < 5 * 60_000 ? 'text-warning' : 'text-muted-foreground';

  const groupView = (g: (typeof section.groups)[number]) => (
    <GroupView
      key={g.id}
      attemptId={attempt.id}
      group={g}
      numbers={numbers}
      responses={responses}
      onChange={setResponse}
      disabled={sectionTimeUp || submitting}
      speakBusy={speakBusy != null}
      onSpeakBusyChange={onSpeakBusyChange}
    />
  );

  return (
    <PracticeFrame
      onExit={() => void exit()}
      exitLabel={exitLabel}
      mainRef={mainRef}
      center={
        <div className="flex min-w-0 items-center gap-2 text-sm">
          <span className="truncate font-medium">{paper.title}</span>
          <span className="shrink-0 text-muted-foreground">·</span>
          <span className="truncate">{section.title}</span>
          <span className="shrink-0 text-muted-foreground tabular-nums">
            {sectionIndex + 1} / {sections.length}
          </span>
        </div>
      }
      right={
        <span className={cn('inline-flex items-center gap-1.5 text-sm tabular-nums', warn)} title={remaining != null ? '这一部分的剩余时间' : '这一部分的用时'}>
          {exiting ? <Loader2 className="size-4 animate-spin" /> : <Clock className="size-4" />}
          {formatDuration(remaining ?? elapsed, 'clock')}
        </span>
      }
    >
      <div className="mx-auto grid w-full max-w-[1400px] grid-cols-[minmax(0,1fr)_15rem] items-start gap-x-6 px-8 py-6">
        <div className="flex min-w-0 flex-col gap-5">
          {/* 部分说明 */}
          <header className="flex flex-col gap-1.5">
            <div className="flex items-center gap-2 select-none">
              <h2 className="text-xl font-semibold">{section.title}</h2>
              <Badge variant="secondary">{SKILL_LABEL[section.skill]}</Badge>
              <span className="text-sm text-muted-foreground tabular-nums">
                {section.score} 分{section.timeLimitSec != null ? ` · 限时 ${formatExamDuration(section.timeLimitSec)}` : ''}
              </span>
            </div>
            {sectionNote(section) && <ExamMarkdown text={sectionNote(section)} className="text-sm text-muted-foreground" />}
            {sectionTimeUp && (
              <p className="mt-1 flex items-center gap-2 rounded-lg bg-warning-soft px-3 py-2 text-sm text-warning" role="status">
                <Lock className="size-4 shrink-0" />
                这一部分的时间到了，答案不能再改
              </p>
            )}
          </header>

          {blocks.map((block, bi) => {
            const key = block.groups[0]?.id ?? bi;
            if (block.passage && listening) {
              const plays = block.groups.map((g) => g.plays).find((p) => p != null) ?? null;
              const passage = block.passage;
              return (
                <div key={key} className="flex flex-col gap-4">
                  <div className="sticky top-0 z-10 rounded-xl border bg-card/95 p-3 shadow-sm backdrop-blur">
                    <ListeningBar passage={passage} plays={plays} used={playsUsed[passage.id] ?? 0} onUse={() => setPlaysUsed((p) => ({ ...p, [passage.id]: (p[passage.id] ?? 0) + 1 }))}
                      onRefund={() => setPlaysUsed((p) => ({ ...p, [passage.id]: Math.max(0, (p[passage.id] ?? 0) - 1) }))}
                    />
                  </div>
                  {block.groups.map(groupView)}
                </div>
              );
            }
            if (block.passage) {
              return (
                <div key={key} className="grid grid-cols-2 items-start gap-5">
                  <article className="sticky top-0 flex max-h-[calc(100svh-8rem)] flex-col gap-3 overflow-y-auto rounded-xl border bg-card p-6">
                    <h3 className="text-lg font-semibold select-text">{block.passage.title}</h3>
                    <p className="leading-relaxed select-text">{block.passage.sentences.join(' ')}</p>
                  </article>
                  <div className="flex min-w-0 flex-col gap-4">{block.groups.map(groupView)}</div>
                </div>
              );
            }
            return <React.Fragment key={key}>{block.groups.map(groupView)}</React.Fragment>;
          })}

          {/* 上一部分 / 下一部分 */}
          <nav className="flex items-center justify-between gap-3 pt-2 select-none">
            {sectionIndex > 0 ? (
              <Button variant="outline" onClick={() => setSectionIndex(sectionIndex - 1)} disabled={speakBusy != null}>
                <ChevronLeft />
                {sections[sectionIndex - 1].title}
              </Button>
            ) : (
              <span />
            )}
            {sectionIndex < sections.length - 1 && (
              <Button variant="outline" onClick={() => setSectionIndex(sectionIndex + 1)} disabled={speakBusy != null}>
                {sections[sectionIndex + 1].title}
                <ChevronRight />
              </Button>
            )}
          </nav>
        </div>

        <ExamSheet
          sections={sheetSections}
          summary={`已答 ${answered} / ${total}`}
          progress={total > 0 ? (answered / total) * 100 : 0}
          onJump={(si, id) => speakBusy == null && jump(si, id)}
          onSection={(si) => speakBusy == null && setSectionIndex(si)}
          footer={
            <>
              {submitError && <InlineError title={submitError.title}>{submitError.message}</InlineError>}
              <Button size="lg" className="w-full transition-none" onClick={requestSubmit} disabled={submitting || speakBusy != null}>
                {submitting && <Loader2 className="animate-spin" />}
                {submitting ? '正在交卷…' : '交卷'}
              </Button>
            </>
          }
        />
      </div>

      <AlertDialog open={confirmSubmit} onOpenChange={setConfirmSubmit}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>还有 {unanswered} 题没答，现在交卷？</AlertDialogTitle>
            <AlertDialogDescription>交卷后不能再改答案，没答的题不得分。</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>取消</AlertDialogCancel>
            <AlertDialogAction onClick={() => void submit()}>交卷</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      <AlertDialog open={timeUpConfirm} onOpenChange={setTimeUpConfirm}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>时间到了，现在交卷？</AlertDialogTitle>
            <AlertDialogDescription>
              {unanswered > 0 ? `还有 ${unanswered} 题没答，没答的题不得分。` : '交卷后不能再改答案。'}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>先不交</AlertDialogCancel>
            <AlertDialogAction onClick={() => void submit()}>交卷</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </PracticeFrame>
  );
};
