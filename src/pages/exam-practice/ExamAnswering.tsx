import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Loader2 } from 'lucide-react';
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
import { formatExamDuration } from '@/utils/exam';
import { sectionNote, showSkillBadge } from '@/utils/examDisplay';
import { ExamMarkdown } from './ExamMarkdown';
import { SKILL_LABEL, type ExamAttempt, type ExamPaper, type ItemResponse, type PaperSection } from '@/types/exam';
import { ExamSheet, type ExamSheetSection } from './ExamSheet';
import { GroupView } from './GroupView';
import { itemDomId } from './ItemViews';
import { ListeningBar } from './ListeningBar';
import { useExamTimer } from './useExamTimer';
import { ExamClock } from './ExamClock';
import { clearLegacyListenPlays, committedListenPlays, loadLegacyListenPlays, mergeListenPlays, sanitizeListenPlays } from './listenPlays';
import { useQuitGuard } from '@/hooks/useQuitGuard';
import { clusterGroups, isAnswered, numberItems, sectionInView } from './paper';

/** 作答变化后多久保存 */
const SAVE_DEBOUNCE_MS = 1500;
/** 每隔多久保存一次用时 */
const SAVE_ELAPSED_MS = 15_000;

const sectionDomId = (id: number) => `exam-section-${id}`;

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
 * 模拟考试的作答：一张卷子从头滚到尾（各部分标题与说明 → 各组题），右边答题卡（点题号跳过去，正在看的部分加粗），
 * 卷子末尾和答题卡上都能交卷。计时按试卷的考试时长倒数（没设时长显示已用时间）；用时记在正在看的部分名下（存法不变）。
 * 作答变化 1.5 秒后保存，另外每 15 秒、退出时、窗口藏起来 / 关窗 / 退出应用前保存用时，退出不丢东西
 * （打开期间登记了退出前保存，关窗 / 退出应用时后端先请这里存完再退出，useQuitGuard）。
 * 听力材料播了几遍随作答一起保存。
 * 时间到了停止作答，弹出关不掉的提示，只能交卷。
 */
export const ExamAnswering: React.FC<ExamAnsweringProps> = ({ paper, attempt, onSubmitted, onExit, exitLabel }) => {
  const toast = useToast();
  const sections = paper.sections;
  const numbers = useMemo(() => numberItems(sections), [sections]);
  const allItems = useMemo(() => sections.flatMap((s) => s.groups.flatMap((g) => g.items.map((it) => it.id))), [sections]);

  const [responses, setResponses] = useState<Record<number, ItemResponse | undefined>>(() => Object.fromEntries(attempt.responses.map((r) => [r.itemId, r.response])));
  const responsesRef = useRef(responses);
  responsesRef.current = responses;
  /** 正在看的部分（用时记在它名下，答题卡上加粗） */
  const [sectionIndex, setSectionIndex] = useState(() => Math.max(0, sections.findIndex((s) => s.id === attempt.currentSection)));
  const section = sections[sectionIndex] ?? sections[0];
  const sectionIdRef = useRef(section?.id ?? null);
  sectionIdRef.current = section?.id ?? null;
  // elapsedOf / snapshot 引用稳定，可以放进依赖
  const { elapsedOf, snapshot } = useExamTimer(attempt.sectionElapsed, section?.id ?? null);

  // ---------- 听力播放次数（随作答存库，离开再进来、换电脑都接着算） ----------
  // 早先的版本存在本机：取两者中较大的合进来，存上之后删掉本机的
  const legacyPlays = useRef(loadLegacyListenPlays(attempt.id));
  const [playsUsed, setPlaysUsed] = useState<Record<number, number>>(() => mergeListenPlays(sanitizeListenPlays(attempt.listenPlays), legacyPlays.current ?? {}));
  const playsRef = useRef(playsUsed);
  playsRef.current = playsUsed;
  /** 已经点了播放、第一句还没播完的那一遍（播不出来会退回，先不报给后端；后端只增不减） */
  const pendingPlays = useRef<Record<number, number>>({});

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
        listenPlays: committedListenPlays(playsRef.current, pendingPlays.current),
        currentSection: sectionIdRef.current,
      });
      if (!r.success) {
        ids.forEach((id) => dirty.current.add(id));
        toast.showToast({ type: 'error', title: '无法保存作答', message: r.error, id: 'exam-save' });
        return false;
      }
      if (legacyPlays.current) {
        legacyPlays.current = null;
        clearLegacyListenPlays(attempt.id);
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

  // 本机还留着早先存的播放遍数：打开时就存一次，合进作答
  useEffect(() => {
    if (legacyPlays.current) void save();
  }, [save]);

  // 窗口藏起来、页面要关：马上存一次，不等防抖
  const flushNow = useCallback(() => {
    window.clearTimeout(debounce.current);
    return save();
  }, [save]);
  useEffect(() => {
    const flush = () => void flushNow();
    const onVisibility = () => document.visibilityState === 'hidden' && flush();
    document.addEventListener('visibilitychange', onVisibility);
    window.addEventListener('pagehide', flush);
    return () => {
      document.removeEventListener('visibilitychange', onVisibility);
      window.removeEventListener('pagehide', flush);
    };
  }, [flushNow]);
  // 关窗 / 退出应用（⌘Q、程序坞退出、Windows 关闭按钮）：后端先请这里存完再退出，没有后台任务时也拦
  useQuitGuard(`exam-attempt:${attempt.id}`, true, flushNow);

  // ---------- 滚动：正在看哪一部分 ----------
  const mainRef = useRef<HTMLElement>(null);
  useEffect(() => {
    const main = mainRef.current;
    if (!main) return;
    const onScroll = () => {
      const tops = sections.map((s) => document.getElementById(sectionDomId(s.id))?.getBoundingClientRect().top ?? Infinity);
      const rect = main.getBoundingClientRect();
      const atBottom = main.scrollTop + main.clientHeight >= main.scrollHeight - 8;
      // 部分的标题过了屏幕中间就算在看这一部分（点题号跳过去时题目在屏幕中间，它的标题在上半屏）
      const at = sectionInView(tops, rect.top + rect.height / 2, atBottom ? rect.bottom - 80 : undefined);
      setSectionIndex((cur) => (cur === at ? cur : at));
    };
    main.addEventListener('scroll', onScroll, { passive: true });
    return () => main.removeEventListener('scroll', onScroll);
  }, [sections]);
  // 接着考：回到上次看的那一部分（只在打开时）
  const resumeAt = useRef(sectionIndex);
  useEffect(() => {
    const at = resumeAt.current;
    if (at > 0 && sections[at]) document.getElementById(sectionDomId(sections[at].id))?.scrollIntoView({ block: 'start' });
  }, [sections]);

  const jump = (_si: number, itemId: number) => document.getElementById(itemDomId(itemId))?.scrollIntoView({ behavior: 'smooth', block: 'center' });
  const goSection = (si: number) => document.getElementById(sectionDomId(sections[si].id))?.scrollIntoView({ behavior: 'smooth', block: 'start' });

  // ---------- 口头作答占用 ----------
  const [speakBusy, setSpeakBusy] = useState<number | null>(null);
  const onSpeakBusyChange = useCallback((itemId: number, busy: boolean) => setSpeakBusy((cur) => (busy ? itemId : cur === itemId ? null : cur)), []);

  // ---------- 计时（整张卷子） ----------
  // 顶栏的计时由 ExamClock 自己每秒刷新；这里只在「时间到」那一刻重渲染一次
  const limitMs = paper.timeLimitSec != null && paper.timeLimitSec > 0 ? paper.timeLimitSec * 1000 : null;
  const totalElapsed = useCallback(() => sections.reduce((sum, s) => sum + elapsedOf(s.id), 0), [sections, elapsedOf]);
  /** 时间到：停止作答，只能交卷 */
  const [timeUp, setTimeUp] = useState(() => limitMs != null && totalElapsed() >= limitMs);
  const markTimeUp = useCallback(() => setTimeUp(true), []);
  useEffect(() => {
    if (limitMs == null || timeUp) return;
    const t = window.setTimeout(markTimeUp, Math.max(0, limitMs - totalElapsed()));
    return () => window.clearTimeout(t);
  }, [limitMs, timeUp, totalElapsed, markTimeUp]);

  // ---------- 听力播放次数 ----------
  const bump = (map: Record<number, number>, id: number, delta: number) => ({ ...map, [id]: Math.max(0, (map[id] ?? 0) + delta) });
  /** 点了播放：先记上，等第一句播出来再报给后端 */
  const startPlay = useCallback((passageId: number) => {
    pendingPlays.current = bump(pendingPlays.current, passageId, 1);
    setPlaysUsed((prev) => bump(prev, passageId, 1));
  }, []);
  /** 第一句播出来了（或这一遍中途停下）：这一遍算数，马上存 */
  const confirmPlay = useCallback(
    (passageId: number) => {
      pendingPlays.current = bump(pendingPlays.current, passageId, -1);
      void save();
    },
    [save],
  );
  /** 第一句就没播出来：这一遍不算 */
  const refundPlay = useCallback((passageId: number) => {
    pendingPlays.current = bump(pendingPlays.current, passageId, -1);
    setPlaysUsed((prev) => bump(prev, passageId, -1));
  }, []);

  // ---------- 交卷 ----------
  const answered = allItems.filter((id) => isAnswered(responses[id])).length;
  const total = allItems.length;
  const [confirmSubmit, setConfirmSubmit] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<{ title: string; message: string } | null>(null);
  /** 交卷没成功时看一眼这次作答：后端已经交上了（命令报了错、或在别处交了卷）就直接去看成绩，不要卡在这里 */
  const alreadySubmitted = async (): Promise<boolean> => {
    const latest = await examService.getAttempt(attempt.id);
    if (latest.success && latest.data.status !== 'in_progress') {
      closed.current = true;
      clearLegacyListenPlays(attempt.id);
      onSubmitted(latest.data);
      return true;
    }
    return false;
  };
  const submit = async () => {
    setConfirmSubmit(false);
    setSubmitting(true);
    setSubmitError(null);
    window.clearTimeout(debounce.current);
    if (!(await save())) {
      if (await alreadySubmitted()) return;
      setSubmitting(false);
      setSubmitError({ title: '无法交卷', message: '作答还没保存上，请稍后再试' });
      return;
    }
    closed.current = true;
    const r = await examService.submitAttempt(attempt.id);
    if (!r.success) {
      closed.current = false;
      if (await alreadySubmitted()) return;
      setSubmitting(false);
      setSubmitError({ title: '无法交卷', message: r.error });
      return;
    }
    clearLegacyListenPlays(attempt.id);
    onSubmitted(r.data);
  };
  const requestSubmit = () => (answered < total ? setConfirmSubmit(true) : void submit());

  // ---------- 退出 ----------
  const [exiting, setExiting] = useState(false);
  const exitFailed = useRef(false);
  /** 考试中点关闭：先确认 */
  const [leaveConfirm, setLeaveConfirm] = useState(false);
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
  const sheetSections: ExamSheetSection[] = sections.map((s, si) => ({
    id: s.id,
    title: s.title,
    current: si === sectionIndex,
    items: s.groups.flatMap((g) => g.items).map((it) => ({ id: it.id, n: numbers.get(it.id) ?? '', state: isAnswered(responses[it.id]) ? ('done' as const) : timeUp ? ('locked' as const) : ('todo' as const) })),
  }));
  const unanswered = total - answered;
  const totalScore = sections.reduce((sum, s) => sum + s.score, 0);
  const locked = timeUp || submitting;

  const groupView = (sectionTitle: string) => (g: PaperSection['groups'][number]) => (
    <GroupView
      key={g.id}
      attemptId={attempt.id}
      sectionTitle={sectionTitle}
      group={g}
      numbers={numbers}
      responses={responses}
      onChange={setResponse}
      disabled={locked}
      speakBusyId={speakBusy}
      onSpeakBusyChange={onSpeakBusyChange}
    />
  );

  const sectionView = (s: PaperSection) => {
    const listening = s.skill === 'listening';
    const note = sectionNote(s);
    return (
      <section key={s.id} id={sectionDomId(s.id)} className="flex scroll-mt-6 flex-col gap-5">
        <header className="flex flex-col gap-1.5 border-b pb-3">
          <div className="flex flex-wrap items-baseline gap-x-2 gap-y-1 select-none">
            <h2 className="text-xl font-semibold">{s.title}</h2>
            {showSkillBadge(s.title, SKILL_LABEL[s.skill]) && <Badge variant="secondary">{SKILL_LABEL[s.skill]}</Badge>}
            <span className="text-sm text-muted-foreground tabular-nums">
              {s.score} 分
            </span>
          </div>
          {note && <ExamMarkdown text={note} className="text-sm text-muted-foreground" />}
        </header>
        {clusterGroups(s.groups).map((block, bi) => {
          const key = block.groups[0]?.id ?? bi;
          if (block.passage && listening) {
            const plays = block.groups.map((g) => g.plays).find((p) => p != null) ?? null;
            const passage = block.passage;
            return (
              <div key={key} className="flex flex-col gap-4">
                <div className="sticky top-0 z-10 rounded-xl border bg-card/95 p-3 shadow-sm backdrop-blur">
                  <ListeningBar
                    passage={passage}
                    plays={plays}
                    used={playsUsed[passage.id] ?? 0}
                    onUse={() => startPlay(passage.id)}
                    onHeard={() => confirmPlay(passage.id)}
                    onRefund={() => refundPlay(passage.id)}
                    disabled={locked}
                  />
                </div>
                {block.groups.map(groupView(s.title))}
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
                <div className="flex min-w-0 flex-col gap-4">{block.groups.map(groupView(s.title))}</div>
              </div>
            );
          }
          return <React.Fragment key={key}>{block.groups.map(groupView(s.title))}</React.Fragment>;
        })}
      </section>
    );
  };

  return (
    <PracticeFrame
      onExit={() => setLeaveConfirm(true)}
      exitLabel={exitLabel}
      mainRef={mainRef}
      center={
        <div className="flex min-w-0 items-center gap-2 text-sm">
          <span className="truncate font-medium">{paper.title}</span>
          <span className="shrink-0 text-muted-foreground">·</span>
          <span className="truncate text-muted-foreground">{section.title}</span>
        </div>
      }
      right={<ExamClock elapsed={totalElapsed} limitSec={limitMs != null ? limitMs / 1000 : null} busy={exiting} onTimeUp={markTimeUp} />}
    >
      <div className="mx-auto grid w-full max-w-[1400px] grid-cols-[minmax(0,1fr)_15rem] items-start gap-x-6 px-8 py-6">
        <div className="flex min-w-0 flex-col gap-10">
          <header className="flex flex-col gap-1 select-none">
            <h1 className="text-2xl font-semibold">{paper.title}</h1>
            <p className="text-sm text-muted-foreground tabular-nums">
              {[`${total} 题`, `总分 ${totalScore}`, limitMs != null ? `限时 ${formatExamDuration(limitMs / 1000)}` : ''].filter(Boolean).join(' · ')}
            </p>
          </header>

          {sections.map(sectionView)}
          <div className="pb-10" />
        </div>

        <ExamSheet
          sections={sheetSections}
          summary={`已答 ${answered} / ${total}`}
          progress={total > 0 ? (answered / total) * 100 : 0}
          onJump={jump}
          onSection={goSection}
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

      {/* 考试中离开：作答已保存，计时暂停，下次接着考 */}
      <AlertDialog open={leaveConfirm && !timeUp} onOpenChange={(o) => !o && !exiting && setLeaveConfirm(false)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>离开考试？</AlertDialogTitle>
            <AlertDialogDescription>
              已答 {answered} / {total} 题。作答会保存{limitMs != null ? '，计时暂停' : ''}，下次可以继续考试。
            </AlertDialogDescription>
          </AlertDialogHeader>
          {exitFailed.current && <InlineError title="作答还没保存上">再点一次「离开」会直接离开，没存上的作答会丢失。</InlineError>}
          <AlertDialogFooter>
            <AlertDialogCancel disabled={exiting}>继续作答</AlertDialogCancel>
            <Button variant="outline" onClick={() => void exit()} disabled={exiting || speakBusy != null}>
              {exiting && <Loader2 className="animate-spin" />}
              离开
            </Button>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      {/* 时间到：停止作答，只能交卷（关不掉；正在录音的等录完存好再弹出） */}
      <AlertDialog open={timeUp && speakBusy == null}>
        <AlertDialogContent onEscapeKeyDown={(e) => e.preventDefault()}>
          <AlertDialogHeader>
            <AlertDialogTitle>考试时间到</AlertDialogTitle>
            <AlertDialogDescription>{unanswered > 0 ? `停止作答，请交卷。还有 ${unanswered} 题没答，没答的题不得分。` : '停止作答，请交卷。'}</AlertDialogDescription>
          </AlertDialogHeader>
          {submitError && <InlineError title={submitError.title}>{submitError.message}</InlineError>}
          <AlertDialogFooter>
            {/* 交卷失败时给一个出口（作答已保存，下次打开接着交卷），不把人困在这里 */}
            {submitError && (
              <Button variant="outline" onClick={() => void exit()} disabled={submitting || exiting}>
                离开
              </Button>
            )}
            <Button onClick={() => void submit()} disabled={submitting}>
              {submitting && <Loader2 className="animate-spin" />}
              {submitting ? '正在交卷…' : '交卷'}
            </Button>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </PracticeFrame>
  );
};
