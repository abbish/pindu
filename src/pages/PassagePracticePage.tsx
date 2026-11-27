import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { notifyGrowthChanged } from '@/utils/badges';
import { PracticeFrame } from '@/components/PracticeFrame';
import { AlertTriangle, BookA, BookOpen, Check, ChevronLeft, ChevronRight, CircleAlert, Clock, GraduationCap, Headphones, Languages, Loader2, Pause, Play, RotateCcw, RotateCw, Snail, Sparkles, X } from 'lucide-react';
import { SpeakButton } from '@/components/SpeakButton';
import type { SpeakStatus } from '@/hooks/useAudioPlayer';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card } from '@/components/ui/card';
import { Label } from '@/components/ui/label';
import { Switch } from '@/components/ui/switch';
import { MicButton } from '@/components/MicButton';
import { Textarea } from '@/components/ui/textarea';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import { PageError } from '@/components/PageError';
import { VocabPractice, vocabSheetGroups } from './passage-practice/VocabPractice';
import { AnswerSheet, type SheetGroup, type SheetState } from './passage-practice/AnswerSheet';
import { OptionList } from './passage-practice/OptionList';
import { AiTeacherPanel } from '@/components/AiTeacher';
import { TodayNext, useTodayNextStep } from '@/components/TodayNext';
import { goTodayStep, todayNextStep } from '@/hooks/usePlanPractice';
import { PracticeResultCard, resultTitle } from '@/components/PracticeResultCard';
import { attemptPercent, gradeOf } from '@/utils/practiceGrade';
import { TodayStepper } from '@/components/TodayStepper';
import { attemptChatId } from '@/services/wordExplanationService';
import { PassageReader } from '@/components/PassageReader';
import { useSentencePlayer } from '@/hooks/useSentencePlayer';
import { useClipTiming } from '@/hooks/useClipTimes';
import { useClipVoice, type ClipVoice } from '@/hooks/useClipVoice';
import type { PassageVideo } from '@/types/video';
import { videoService } from '@/services/videoService';
import { cn } from '@/lib/utils';
import { passageService } from '@/services/passageService';
import { formatDateTime, formatDuration } from '@/utils/datetime';
import { MODE_LABEL, MODE_TAB, MODE_TAB_TITLE, formsOf, splitWithBlanks } from '@/utils/passage';
import type { ClozeResult, Passage, PassageAttempt, PassageMode, PassageQuestion, PassageSentence, QuestionResult, QuestionSet } from '@/types/passage';
import type { NavigateFn, PassagePracticeReturn } from '../navigation';

export interface PassagePracticePageProps {
  setId?: number;
  mode?: PassageMode;
  /** 从计划里的短文任务进入：作答计入这个计划 */
  planId?: number;
  /** 练完 / 退出回到哪里（默认短文详情） */
  returnTo?: PassagePracticeReturn;
  /** 回看完成的那一次（只读；「再做一次」开新的自由练习，D86） */
  attemptId?: number;
  /** 从练习记录页打开：退出回到练习记录页 */
  fromRecords?: boolean;
  onNavigate?: NavigateFn;
}

const OPEN_MAX = 500;
/** 开放题满分（与后端 passage_rules::OPEN_MAX_SCORE 一致） */
const OPEN_MAX_SCORE = 4;

/** 题目 / 空位的 DOM id（提交时定位第一个没作答的） */
const questionDomId = (id: number) => `passage-question-${id}`;

// ==================== 听力播放器 ====================

const NO_SENTENCES: PassageSentence[] = [];
const NO_TEXTS: string[] = [];

/**
 * 逐句听（播放条）：上一句 / 播放·暂停 / 下一句 → 句子进度（每段一句，可点哪句听哪句）→ 重听本句、慢速。
 * 答题时不显示原文。视频切片用原声，其余用合成语音。
 */
/** 单句朗读按钮：这一句在播放中就显示状态，再点停止 */
const sentenceSpeak = (player: ListeningPlayerHandle, index: number): { status: SpeakStatus; onClick: () => void } => {
  const status: SpeakStatus = player.current !== index || !(player.playing || player.loading) ? 'idle' : player.loading ? 'loading' : 'playing';
  return { status, onClick: () => (status === 'idle' ? player.play(index, true) : player.stop()) };
};

/** 逐句播放器（合成语音与视频原声两种实现的共同部分） */
interface ListeningPlayerHandle {
  current: number | null;
  playing: boolean;
  loading: boolean;
  play: (index: number, onlyThis?: boolean) => unknown;
  stop: () => void;
}

const ListeningPlayer: React.FC<{
  player: ListeningPlayerHandle;
  total: number;
  slow: boolean;
  onSlowChange: (slow: boolean) => void;
  /** 场景片段：原声 / AI 朗读（普通短文没有） */
  voice?: { value: ClipVoice; onChange: (voice: ClipVoice) => void };
}> = ({ player, total, slow, onSlowChange, voice }) => {
  const texts = Array.from({ length: total });
  const current = player.current ?? 0;
  const go = (delta: number) => player.play(Math.min(texts.length - 1, Math.max(0, current + delta)), true);
  return (
    <div className="flex items-center gap-3 select-none">
      <div className="flex items-center gap-1">
        <Button variant="ghost" size="icon" aria-label="上一句" onClick={() => go(-1)} disabled={current === 0}>
          <ChevronLeft />
        </Button>
        <Button size="icon" className="size-10 rounded-full" aria-label={player.playing ? '暂停' : '播放'} onClick={() => (player.playing ? player.stop() : player.play(current))}>
          {player.loading ? <Loader2 className="animate-spin" /> : player.playing ? <Pause /> : <Play />}
        </Button>
        <Button variant="ghost" size="icon" aria-label="下一句" onClick={() => go(1)} disabled={current >= texts.length - 1}>
          <ChevronRight />
        </Button>
      </div>
      <div className="min-w-0 flex-1 space-y-1.5">
        <div className="flex items-center gap-1.5 text-xs text-muted-foreground">
          <Headphones className="size-3.5" />第 {current + 1} / {texts.length} 句
        </div>
        <div className="flex gap-1">
          {texts.map((_, i) => (
            <button
              key={i}
              type="button"
              aria-label={`听第 ${i + 1} 句`}
              onClick={() => player.play(i, true)}
              className={cn('h-2 flex-1 rounded-full transition-colors hover:bg-primary/70', i < current ? 'bg-primary/40' : i === current ? 'bg-primary' : 'bg-border')}
            />
          ))}
        </div>
      </div>
      <div className="flex items-center gap-1">
        {voice && (
          <ToggleGroup
            type="single"
            value={voice.value}
            onValueChange={(v) => {
              if (!v || v === voice.value) return;
              player.stop();
              voice.onChange(v as ClipVoice);
            }}
            className="mr-1 rounded-lg bg-muted p-0.5"
            aria-label="朗读声音"
          >
            <ToggleGroupItem value="original" className="h-7 rounded-md px-2.5 text-xs data-[state=on]:bg-background data-[state=on]:shadow-sm" title="视频原声">
              原声
            </ToggleGroupItem>
            <ToggleGroupItem value="ai" className="h-7 rounded-md px-2.5 text-xs data-[state=on]:bg-background data-[state=on]:shadow-sm" title="AI 朗读">
              AI 朗读
            </ToggleGroupItem>
          </ToggleGroup>
        )}
        <Button variant="ghost" size="sm" onClick={() => player.play(current, true)}>
          <RotateCcw />
          重听本句
        </Button>
        <Button variant={slow ? 'secondary' : 'ghost'} size="sm" onClick={() => onSlowChange(!slow)} aria-pressed={slow}>
          <Snail />
          慢速
        </Button>
      </div>
    </div>
  );
};

// ==================== 选词填空 ====================

/**
 * 原文里的空位：点一下选中它（当前空位高亮），再在「选词填空」卡片的词库里点词填入。
 * 交卷后显示对错（错的划掉，标出正确答案）。
 */
const ClozeBlank: React.FC<{
  index: number;
  value: string;
  /** 当前要填的空 */
  active: boolean;
  result?: ClozeResult;
  /** 提交时还没填（标红提示） */
  missing?: boolean;
  /** 用于提交时定位到第一个没作答的空 */
  id?: string;
  onActivate: () => void;
}> = ({ index, value, active, result, missing, id, onActivate }) => {
  if (result) {
    return result.correct ? (
      <span className="rounded bg-success-soft px-1.5 font-medium text-success">{result.answer}</span>
    ) : (
      <span className="rounded bg-destructive/10 px-1.5">
        {result.given && <span className="mr-1 text-destructive line-through">{result.given}</span>}
        <span className="font-medium text-success">{result.answer}</span>
      </span>
    );
  }
  return (
    <button
      id={id}
      type="button"
      onClick={onActivate}
      className={cn(
        'mx-0.5 inline-flex min-w-20 items-baseline justify-center rounded-md border-b-2 border-dashed px-2 align-baseline outline-none transition-colors select-none focus-visible:ring-[3px] focus-visible:ring-ring/50',
        value ? 'border-solid border-primary bg-accent font-medium text-accent-foreground' : 'border-muted-foreground/50 bg-muted text-muted-foreground hover:bg-accent',
        active && 'ring-2 ring-primary ring-offset-1 ring-offset-background',
        missing && 'border-destructive bg-destructive/10 text-destructive hover:bg-destructive/15',
      )}
      aria-label={`第 ${index + 1} 空${value ? `：${value}` : missing ? '：还没有填' : ''}`}
      aria-pressed={active}
      aria-invalid={missing || undefined}
    >
      {value || `(${index + 1})`}
    </button>
  );
};

/**
 * 「选词填空」卡片（题目列表第一张）：各空位（点选切换）→ 词库（点词填入当前空，自动跳到下一个没填的空）。
 * 一个词只能用一次，用过的灰掉；当前空已填时可以清空。
 */
const ClozeCard: React.FC<{
  blanks: { id: number; value: string; missing: boolean }[];
  activeId: number | null;
  bank: string[];
  used: Set<string>;
  onActivate: (id: number) => void;
  onPick: (word: string) => void;
  onClear: () => void;
  /** 嵌在别的区块里（听句填空）：不画外框与标题 */
  embedded?: boolean;
}> = ({ blanks, activeId, bank, used, onActivate, onPick, onClear, embedded }) => {
  const activeIndex = blanks.findIndex((b) => b.id === activeId);
  const active = blanks[activeIndex];
  const body = (
    <>
      <div className="flex flex-wrap items-center gap-1.5">
        {blanks.map((b, i) => (
          <button
            key={b.id}
            type="button"
            onClick={() => onActivate(b.id)}
            className={cn(
              'h-8 min-w-12 rounded-md border px-2.5 text-sm tabular-nums transition-colors',
              b.value ? 'border-primary/50 bg-accent text-accent-foreground' : 'border-dashed text-muted-foreground',
              b.id === activeId && 'ring-2 ring-primary',
              b.missing && 'border-destructive text-destructive'
            )}
            aria-pressed={b.id === activeId}
          >
            ({i + 1}){b.value && ` ${b.value}`}
          </button>
        ))}
        {active?.value && (
          <Button variant="ghost" size="sm" className="h-8" onClick={onClear}>
            清空第 {activeIndex + 1} 空
          </Button>
        )}
      </div>
      <div className="flex flex-wrap gap-2 border-t pt-3">
        {bank.map((w) => {
          const taken = used.has(w.toLowerCase()) && w.toLowerCase() !== active?.value.toLowerCase();
          return (
            <Button key={w} variant="outline" size="sm" className="h-9 rounded-full px-4 text-base" disabled={taken || !active} onClick={() => onPick(w)}>
              {w}
            </Button>
          );
        })}
      </div>
    </>
  );
  if (embedded) return <div className="flex flex-col gap-3">{body}</div>;
  return (
    <Card className="gap-3 px-5 py-4">
      <div className="flex items-baseline gap-2">
        <h3 className="font-semibold">选词填空</h3>
        <span className="text-sm text-muted-foreground">{active ? `正在填第 ${activeIndex + 1} 空` : `${blanks.length} 空`}</span>
      </div>
      {body}
    </Card>
  );
};

// ==================== 题目 ====================

/** 比较用：小写、只留字母数字 */
const normalize = (s: string) => s.toLowerCase().replace(/[^a-z0-9]+/g, ' ').trim();

/**
 * 「参考表达」是在学生原回答基础上改好的一句：0 分（空白、非英文、答非所问）没有可改的，
 * 或与参考答案基本相同时不再显示，避免与「参考答案」重复。
 */
const showSuggestion = (suggestion: string, score: number | null, reference?: string | null) => {
  if (score === 0) return false;
  if (!reference) return true;
  const a = normalize(suggestion);
  const b = normalize(reference);
  return a !== b && !a.includes(b) && !b.includes(a);
};

/** 读 / 写没交卷的答案（浏览器存储可能不可用：读不到当作没有，写不了就算了） */
function readDraft(key: string): Record<string, unknown> {
  try {
    const raw = localStorage.getItem(key);
    const value: unknown = raw ? JSON.parse(raw) : null;
    return value && typeof value === 'object' ? (value as Record<string, unknown>) : {};
  } catch {
    return {};
  }
}
function writeDraft(key: string, answers: Record<number, string>) {
  try {
    if (Object.values(answers).some((v) => v.trim())) localStorage.setItem(key, JSON.stringify(answers));
    else localStorage.removeItem(key);
  } catch {
    // 存不了只是下次不能接着填
  }
}

const QuestionItem: React.FC<{
  index: number;
  question: PassageQuestion;
  value: string;
  onChange: (value: string) => void;
  result?: QuestionResult;
  /** 提交时还没作答（标红并提示） */
  missing?: boolean;
  /** 用于提交时定位到第一道没作答的题 */
  id?: string;
}> = ({ index, question, value, onChange, result, missing, id }) => {
  const done = Boolean(result);
  /** 说话转文字要一两秒：拼到那时的答案后面 */
  const valueRef = useRef(value);
  valueRef.current = value;
  const badge =
    result?.correct === true ? (
      <Badge className="bg-success-soft text-success">
        <Check />
        正确
      </Badge>
    ) : result?.correct === false ? (
      <Badge variant="destructive">
        <X />
        错误
      </Badge>
    ) : result?.score != null ? (
      <Badge variant="secondary">{result.score} / {OPEN_MAX_SCORE} 分</Badge>
    ) : null;
  const kindLabel = question.kind === 'true_false' ? '判断题' : question.kind === 'open' ? '开放题' : '选择题';

  return (
    <div id={id} className={cn('flex flex-col gap-3 rounded-xl border bg-card p-4 transition-colors', missing && 'border-destructive')} aria-invalid={missing || undefined}>
      <div className="flex items-start gap-2">
        <span className="mt-0.5 flex size-6 shrink-0 items-center justify-center rounded-full bg-muted text-xs font-medium tabular-nums select-none">{index}</span>
        <div className="min-w-0 flex-1 font-medium">
          <span className="mr-1.5 text-xs font-normal text-muted-foreground select-none">{kindLabel}</span>
          {question.stem}
        </div>
        {badge}
      </div>

      {question.kind === 'choice' && <OptionList options={question.options} value={value} answer={question.answer} locked={done} onChoose={onChange} className="pl-8" />}

      {question.kind === 'true_false' && (
        <ToggleGroup type="single" value={value} onValueChange={(v) => v && onChange(v)} disabled={done} className="ml-8 w-fit rounded-lg bg-muted p-0.5" aria-label="判断">
          {[
            ['true', '正确 True'],
            ['false', '错误 False'],
          ].map(([v, label]) => (
            <ToggleGroupItem
              key={v}
              value={v}
              className={cn('h-8 rounded-md px-4 data-[state=on]:bg-background data-[state=on]:shadow-sm', done && question.answer === v && 'text-success')}
            >
              {label}
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
      )}

      {question.kind === 'open' && (
        <div className="pl-8">
          {done ? (
            <p className="rounded-md bg-muted/60 px-3 py-2 whitespace-pre-wrap select-text">{value || <span className="text-muted-foreground">（没有作答）</span>}</p>
          ) : (
            <>
              <Textarea
                value={value}
                onChange={(e) => onChange(e.target.value)}
                maxLength={OPEN_MAX}
                placeholder="用英文回答"
                className="min-h-24 resize-none"
                aria-invalid={missing || undefined}
              />
              <div className="mt-1 flex items-center justify-end gap-2 text-xs text-muted-foreground tabular-nums">
                <MicButton label="用英语说" language="en" onText={(text) => onChange((valueRef.current.trim() ? `${valueRef.current.trimEnd()} ${text}` : text).slice(0, OPEN_MAX))} />
                {value.length} / {OPEN_MAX}
              </div>
            </>
          )}
        </div>
      )}

      {missing && (
        <p className="ml-8 flex items-center gap-1.5 text-sm text-destructive" role="alert">
          <CircleAlert className="size-4" />
          还没有作答
        </p>
      )}

      {done && (question.explanation || result?.feedback || question.referenceAnswer) && (
        <div className="ml-8 flex flex-col gap-1.5 rounded-md bg-muted/40 px-3 py-2 text-sm select-text">
          {question.kind !== 'open' && question.explanation && <p className="text-muted-foreground">解析：{question.explanation}</p>}
          {question.kind === 'open' && (
            <>
              {result?.feedback && (
                <p>
                  <Sparkles className="mr-1 inline size-3.5 text-primary" />
                  {result.feedback}
                </p>
              )}
              {result?.suggestion && showSuggestion(result.suggestion, result.score, question.referenceAnswer) && <p className="text-muted-foreground">参考表达：{result.suggestion}</p>}
              {question.referenceAnswer && <p className="text-muted-foreground">参考答案：{question.referenceAnswer}</p>}
            </>
          )}
        </div>
      )}
    </div>
  );
};

// ==================== 页面 ====================

/**
 * 按题组练习（专注模式整窗页面）。阅读：看着原文做选词填空与阅读题；听力：逐句听（不看原文），选词填空为「听句填空」（只显示所在句子并挖空）。
 * 提交后同页显示对错、解析、开放题评分与评语，并展开原文与翻译。
 */
export const PassagePracticePage: React.FC<PassagePracticePageProps> = ({ setId, mode = 'reading', planId, returnTo, attemptId, fromRecords, onNavigate }) => {
  /** 正在回看的那一次（「再做一次」后为空，开始新的作答） */
  const [reviewId, setReviewId] = useState<number | null>(attemptId ?? null);
  const [set, setSet] = useState<QuestionSet | null>(null);
  const [passage, setPassage] = useState<Passage | null>(null);
  /** 视频切片：听力用原声 */
  /** 场景片段的短片：听力可以用原声 */
  const [clip, setClip] = useState<PassageVideo | null>(null);
  const [attempt, setAttempt] = useState<PassageAttempt | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [answers, setAnswers] = useState<Record<number, string>>({});
  /** 选词填空当前选中的空（null = 第一个没填的空） */
  const [activeBlank, setActiveBlank] = useState<number | null>(null);
  const [submitting, setSubmitting] = useState(false);
  /** 这套题是今天计划里还没做的一项（D80）：交卷后接着做下一项；再练一次、自由练习交卷后原地看结果 */
  const [inTodayFlow, setInTodayFlow] = useState(false);
  const [regrading, setRegrading] = useState(false);
  /** AI 老师点评这次练习的面板 */
  const [teacherOpen, setTeacherOpen] = useState(false);
  /** 交卷后只看做错的题 */
  const [wrongOnly, setWrongOnly] = useState(false);
  const [submitError, setSubmitError] = useState<{
    title: string;
    message: string;
  } | null>(null);
  const [showZh, setShowZh] = useState(false);
  /** 点过提交但还有题没作答：标出没作答的题 */
  const [showMissing, setShowMissing] = useState(false);
  const startedAt = useRef(Date.now());
  const [now, setNow] = useState(Date.now());

  const finished = attempt?.status === 'completed';
  // 计划里的练习：做完后再查今天的下一项（做完之前查到的会是这一项自己）
  const next = useTodayNextStep(finished && planId ? planId : undefined);
  // 交卷后回到顶部：先看到结果和「开始下一项」，题目解析在下面按需看
  const mainRef = useRef<HTMLElement>(null);
  useEffect(() => {
    if (finished) mainRef.current?.scrollTo({ top: 0, behavior: 'smooth' });
  }, [finished]);

  /** 没交卷的答案存在这台电脑上（退出不丢，下次打开接着做；交卷后清掉） */
  const draftKey = `pindu:answers:${setId ?? 0}:${mode}:${planId ?? ''}`;
  const load = useCallback(async () => {
    if (!setId) return setLoadError('缺少题组');
    setLoadError(null);
    const s = await passageService.getQuestionSet(setId);
    if (!s.success) return setLoadError(s.error);
    const [p, a, todayTasks] = await Promise.all([
      passageService.getPassage(s.data.passageId),
      reviewId !== null ? passageService.getAttempt(reviewId) : passageService.startAttempt(setId, mode, planId),
      planId && reviewId === null ? passageService.getTodayPassageTasks() : Promise.resolve(null),
    ]);
    setInTodayFlow(
      !!planId &&
        !!todayTasks?.success &&
        todayTasks.data.some((t) => t.planId === planId && t.setId === setId && t.mode === mode && t.status !== 'completed')
    );
    if (!p.success) return setLoadError(p.error);
    if (!a.success) return setLoadError(a.error);
    if (reviewId !== null && (a.data.setId !== setId || a.data.status !== 'completed')) return setLoadError('这次练习还没做完，或者不是这套题的');
    setSet(s.data);
    setPassage(p.data);
    if (p.data.origin === 'video') {
      const v = await videoService.getPassageVideo(p.data.id);
      setClip(v.success ? (v.data ?? null) : null);
    }
    setAttempt(a.data);
    // 上次没交卷就退出了：接着填（只认这套题里的题）
    const ids = new Set(s.data.questions.map((q) => q.id));
    const saved: Record<number, string> = {};
    for (const [id, v] of Object.entries(readDraft(draftKey))) if (ids.has(Number(id)) && typeof v === 'string') saved[Number(id)] = v;
    setAnswers(saved);
    setSubmitError(null);
    setShowMissing(false);
    startedAt.current = Date.now();
  }, [setId, mode, planId, draftKey, reviewId]);

  useEffect(() => {
    load();
  }, [load]);

  // 边填边存（交卷后不再存）
  useEffect(() => {
    if (!attempt || attempt.status === 'completed') return;
    writeDraft(draftKey, answers);
  }, [answers, attempt, draftKey]);

  useEffect(() => {
    if (finished) return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [finished]);

  const texts = useMemo(() => passage?.sentences.map((s) => s.en) ?? [], [passage]);
  /** 听力播放（播放条与听句填空共用）：场景片段可选原声（按声音校准过的句子时间）或 AI 朗读，其余用 AI 朗读 */
  const [slow, setSlow] = useState(false);
  const [voice, setVoice] = useClipVoice();
  const { sentences: clipTimes, ready: clipReady } = useClipTiming(clip, passage?.sentences ?? NO_SENTENCES, passage?.id);
  const clipSource = useMemo(() => (clip && voice === 'original' ? { url: clip.clipUrl, sentences: clipTimes, ready: clipReady } : null), [clip, voice, clipTimes, clipReady]);
  const listenPlayer: ListeningPlayerHandle = useSentencePlayer(mode === 'listening' ? texts : NO_TEXTS, { speed: slow ? 'slow' : 'normal', clip: clipSource });
  const clozeQuestions = useMemo(() => set?.questions.filter((q) => q.kind === 'cloze') ?? [], [set]);
  /** 词汇理解：词组在句子里的写法（拆开用的按它标出） */
  const vocabForms = useMemo(() => formsOf(passage?.targetWords ?? []), [passage]);
  const otherQuestions = useMemo(() => set?.questions.filter((q) => q.kind !== 'cloze') ?? [], [set]);

  const back = () => {
    if (fromRecords) return onNavigate?.('practice-records');
    if (returnTo === 'plan-detail' && planId) return onNavigate?.('plan-detail', { planId, tab: 'passages' });
    if (returnTo === 'home') return onNavigate?.('home');
    if (returnTo === 'calendar') return onNavigate?.('calendar');
    // 词汇本的题（练习载体，D69）回到词汇本的「词汇理解」
    if (passage?.wordBookId) return onNavigate?.('wordbook-detail', { id: passage.wordBookId, tab: 'vocab' });
    return passage ? onNavigate?.('passage-detail', { passageId: passage.id, clip: passage.origin === 'video' || undefined, tab: MODE_TAB[mode] }) : onNavigate?.('passages');
  };
  /** back() 去向的按钮文案 */
  const backLabel =
    fromRecords ? '返回练习记录'
    : returnTo === 'plan-detail' && planId ? '返回计划'
    : returnTo === 'home' ? '返回首页'
    : returnTo === 'calendar' ? '返回日历'
    : passage?.wordBookId ? '返回词汇本'
    : passage ? '返回短文' : '返回短文库';
  // 没交卷的答案已经存好，退出不用确认（下次打开接着做）
  const requestExit = back;
  const setAnswer = (id: number, value: string) => setAnswers((prev) => ({ ...prev, [id]: value }));

  const submit = async () => {
    if (!set || !attempt) return;
    // 必须全部作答：标出没作答的题，定位并聚焦第一道
    const missing = [...clozeQuestions, ...otherQuestions].filter((q) => !(answers[q.id] ?? '').trim());
    if (missing.length > 0) {
      setShowMissing(true);
      setSubmitError(null);
      // 配对题一组只有第一个词带 id：取第一个找得到位置的
      const el = missing.map((q) => document.getElementById(questionDomId(q.id))).find(Boolean) ?? null;
      el?.scrollIntoView({ block: 'center', behavior: 'smooth' });
      const focusable = el?.matches('button') ? el : el?.querySelector<HTMLElement>('textarea, button:not([disabled])');
      focusable?.focus({ preventScroll: true });
      return;
    }
    setSubmitting(true);
    setSubmitError(null);
    const result = await passageService.submitAttempt({
      attemptId: attempt.id,
      activeTime: Date.now() - startedAt.current,
      answers: [...clozeQuestions, ...otherQuestions].map((q) => ({
        questionId: q.id,
        value: answers[q.id] ?? '',
      })),
    });
    if (!result.success) {
      setSubmitting(false);
      setSubmitError({ title: '无法提交答案', message: result.error });
      return;
    }
    writeDraft(draftKey, {});
    // 今天计划里的一项（D80）：交卷后直接进入今天的下一项，最后一项做完看今天的学习总结（逐题对错在总结里看）；
    // 开放题没评上分时留在本页，可以「重新评分」
    if (planId && inTodayFlow && !result.data.gradingError) {
      const next = await todayNextStep(planId);
      if (next.step) return goTodayStep(next.step, planId, onNavigate, returnTo ?? 'plan-detail');
      return onNavigate?.('today-summary', { planId, returnTo });
    }
    setSubmitting(false);
    setAttempt(result.data);
    // 停在结果上：有新徽章就庆祝（接着做下一项的，到今天的学习总结时再庆祝）
    notifyGrowthChanged();
  };

  const regrade = async () => {
    if (!attempt) return;
    setRegrading(true);
    const result = await passageService.regradeOpen(attempt.id);
    setRegrading(false);
    if (result.success) setAttempt(result.data);
    else setSubmitError({ title: '无法重新评分', message: result.error });
  };

  const total = clozeQuestions.length + otherQuestions.length;
  const isMissing = (id: number) => showMissing && !finished && !(answers[id] ?? '').trim();
  const answered = [...clozeQuestions, ...otherQuestions].filter((q) => (answers[q.id] ?? '').trim()).length;

  const frame = (content: React.ReactNode) => (
    <PracticeFrame
      onExit={requestExit}
      exitLabel="退出练习"
      mainRef={mainRef}
      // 今天的几项练习（D74）：计划里做的显示步骤条，这一项写已答几题；自由练习显示这篇的名字
      center={
          <TodayStepper
            planId={planId}
            current={{ kind: 'passage', passageId: passage?.id ?? 0, setId: setId ?? null, mode }}
            currentDone={finished}
            detail={set && !finished ? <span title="已作答 / 全部题目">{answered} / {total}</span> : undefined}
            fallback={passage ? `${MODE_TAB_TITLE[mode]} · ${passage.title}` : MODE_TAB_TITLE[mode]}
          />
      }
      right={
        set && !finished ? (
          <span className="inline-flex items-center gap-1.5 text-sm text-muted-foreground tabular-nums" title="用时">
            <Clock className="size-4" />
            {formatDuration(now - startedAt.current, 'clock')}
          </span>
        ) : undefined
      }
    >
      {content}
    </PracticeFrame>
  );

  if (loadError) {
    return frame(
      <div className="mx-auto w-full max-w-2xl px-8 py-10">
        <PageError
          title="无法打开这套题"
          message={loadError}
          onRetry={load}
          back={{ label: backLabel, onClick: back }}
        />
      </div>,
    );
  }
  if (!set || !passage || !attempt) {
    return frame(
      <div className="flex h-full items-center justify-center text-muted-foreground" role="status">
        <Loader2 className="mr-2 size-5 animate-spin" />
        正在打开…
      </div>,
    );
  }

  const clozeResultOf = (id: number) => attempt.clozeResults.find((r) => r.questionId === id);
  const resultOf = (id: number) => attempt.questionResults.find((r) => r.questionId === id);
  const valueOf = (q: PassageQuestion) => (finished ? ((q.kind === 'cloze' ? clozeResultOf(q.id)?.given : resultOf(q.id)?.given) ?? '') : (answers[q.id] ?? ''));
  /** 交卷后算「错题」：客观题答错、开放题没拿满分（选词填空在原文里看） */
  const isWrong = (q: PassageQuestion) => {
    const r = resultOf(q.id);
    return r?.correct === false || (q.kind === 'open' && r?.score != null && r.score < OPEN_MAX_SCORE);
  };
  const wrongCount = finished ? otherQuestions.filter(isWrong).length : 0;
  const shownQuestions = finished && wrongOnly ? otherQuestions.filter(isWrong) : otherQuestions;
  /** 答题卡（右侧）：选词填空一组，其余按题型连着分组；题号与题卡一致 */
  const stateOf = (q: PassageQuestion): SheetState => {
    if (finished) return (q.kind === 'cloze' ? clozeResultOf(q.id)?.correct : !isWrong(q)) ? 'right' : 'wrong';
    if (isMissing(q.id)) return 'missing';
    return (answers[q.id] ?? '').trim() ? 'done' : 'todo';
  };
  const sheetGroups: SheetGroup[] =
    mode === 'vocab'
      ? vocabSheetGroups(otherQuestions, { finished, given: (id) => (finished ? (resultOf(id)?.given ?? '') : (answers[id] ?? '')), isMissing, domId: questionDomId })
      : [
          ...(clozeQuestions.length > 0
            ? [{ title: mode === 'listening' ? '听句填空' : '选词填空', items: clozeQuestions.map((q, i) => ({ key: String(q.id), n: i + 1, domId: questionDomId(q.id), state: stateOf(q) })) }]
            : []),
          ...otherQuestions.reduce<SheetGroup[]>((groups, q, i) => {
            const title = q.kind === 'true_false' ? '判断题' : q.kind === 'open' ? '开放题' : '选择题';
            const item = { key: String(q.id), n: i + 1, domId: questionDomId(q.id), state: stateOf(q) };
            const last = groups[groups.length - 1];
            if (last?.title === title) last.items.push(item);
            else groups.push({ title, items: [item] });
            return groups;
          }, []),
        ];
  const sheetError = showMissing && !finished && answered < total ? { title: `还有 ${total - answered} 题未作答`, message: '答题卡上标红的题号点一下就能跳过去' } : submitError;
  const sheet = (
    <AnswerSheet
      groups={sheetGroups}
      answered={answered}
      total={total}
      finished={finished}
      submitting={submitting}
      submitError={sheetError}
      onSubmit={() => void submit()}
      footer={
        wrongCount > 0 && wrongCount < otherQuestions.length ? (
          <span className="flex items-center gap-2">
            <Switch id="pp-wrong" checked={wrongOnly} onCheckedChange={setWrongOnly} />
            <Label htmlFor="pp-wrong" className="font-normal">
              只看错题（{wrongCount}）
            </Label>
          </span>
        ) : undefined
      }
    />
  );
  const usedWords = new Set(clozeQuestions.map((q) => (answers[q.id] ?? '').toLowerCase()).filter(Boolean));
  const blankNumber = new Map(clozeQuestions.map((q, i) => [q.id, i]));
  /** 当前要填的空：没选过时是第一个没填的空 */
  const currentBlank = activeBlank ?? clozeQuestions.find((q) => !(answers[q.id] ?? '').trim())?.id ?? clozeQuestions[0]?.id ?? null;
  /** 点词：填入当前空，跳到下一个没填的空（往后找，找不到从头找） */
  const pickWord = (word: string) => {
    if (currentBlank === null) return;
    setAnswer(currentBlank, word);
    const order = clozeQuestions.map((q) => q.id);
    const from = order.indexOf(currentBlank);
    const rest = [...order.slice(from + 1), ...order.slice(0, from)];
    const next = rest.find((id) => !(answers[id] ?? '').trim());
    setActiveBlank(next ?? currentBlank);
  };
  const clozeCard = (embedded = false) =>
    clozeQuestions.length > 0 && !finished ? (
      <ClozeCard
        embedded={embedded}
        blanks={clozeQuestions.map((q) => ({ id: q.id, value: answers[q.id] ?? '', missing: isMissing(q.id) }))}
        activeId={currentBlank}
        bank={set.clozeBank}
        used={usedWords}
        onActivate={(id) => {
          setActiveBlank(id);
          document.getElementById(questionDomId(id))?.scrollIntoView({ behavior: 'smooth', block: 'center' });
        }}
        onPick={pickWord}
        onClear={() => currentBlank !== null && setAnswer(currentBlank, '')}
      />
    ) : null;

  /** 阅读模式的正文：选词填空的句子按空位拆开 */
  const renderSentence = (index: number) => {
    const blanks = clozeQuestions.filter((q) => q.sentenceIndex === index).map((q) => ({ questionId: q.id, word: q.answer ?? q.stem }));
    if (blanks.length === 0) return passage.sentences[index].en;
    return splitWithBlanks(passage.sentences[index].en, blanks).map((part, j) => {
      if (part.kind === 'text') return <React.Fragment key={j}>{part.text}</React.Fragment>;
      const question = clozeQuestions.find((q) => q.id === part.questionId);
      return (
        <ClozeBlank
          key={j}
          index={blankNumber.get(part.questionId) ?? 0}
          value={question ? valueOf(question) : ''}
          active={!finished && currentBlank === part.questionId}
          result={finished ? clozeResultOf(part.questionId) : undefined}
          missing={isMissing(part.questionId)}
          id={questionDomId(part.questionId)}
          onActivate={() => setActiveBlank(part.questionId)}
        />
      );
    });
  };

  const showText = mode === 'reading' || finished;
  /** 听力作答中（不看原文）：单栏布局 */
  const listeningOnly = mode === 'listening' && !showText;

  const questionsSection = (
        <section className="flex flex-col gap-3">
          {mode === 'reading' && clozeCard()}
          {shownQuestions.map((q) => (
            <QuestionItem
              key={q.id}
              id={questionDomId(q.id)}
              index={otherQuestions.indexOf(q) + 1}
              question={q}
              value={valueOf(q)}
              result={finished ? resultOf(q.id) : undefined}
              missing={isMissing(q.id)}
              onChange={(v) => setAnswer(q.id, v)}
            />
          ))}
          {otherQuestions.length === 0 && (
            <p className="rounded-xl border border-dashed px-4 py-6 text-center text-sm text-muted-foreground">请在原文中作答</p>
          )}
        </section>
  );

  return frame(
    // 左边是题目（阅读还有原文），右边是跟着页面固定的答题卡：题号导航、进度、提交
    <div className="mx-auto grid w-full max-w-[1400px] grid-cols-[minmax(0,1fr)_15rem] items-start gap-x-6 gap-y-5 px-8 py-6">
      {finished && (
        <div className="col-span-2">
        <PracticeResultCard
          grade={gradeOf(attemptPercent(attempt))}
          title={resultTitle(MODE_TAB_TITLE[mode], planId ? next : null)}
          notes={[
            reviewId !== null && attempt.completedAt ? <span className="text-muted-foreground">这是 {formatDateTime(attempt.completedAt)} 做的一次，下面是当时的答案</span> : null,
            attempt.gradingError ? (
              <span className="flex items-center gap-2 text-warning">
                <AlertTriangle className="size-4" />
                {attempt.gradingError}
                <Button variant="outline" size="sm" className="h-7" onClick={regrade} disabled={regrading}>
                  {regrading ? <Loader2 className="animate-spin" /> : <RotateCw />}
                  重新评分
                </Button>
              </span>
            ) : null,
          ]}
          metrics={[
            ...(attempt.objectiveTotal > 0 ? [{ label: '答对', value: `${attempt.objectiveCorrect} / ${attempt.objectiveTotal}` }] : []),
            ...(attempt.openTotal != null ? [{ label: '开放题', value: attempt.openScore == null ? '待评分' : `${attempt.openScore} / ${attempt.openTotal}` }] : []),
            { label: '正确率', value: `${attemptPercent(attempt).toFixed(1)}%` },
            { label: '用时', value: formatDuration(attempt.activeTime) },
          ]}
          tools={
            <>
              <Button variant="outline" size="sm" onClick={() => setTeacherOpen(true)}>
                <GraduationCap />
                AI 老师点评
              </Button>
              <Button variant="outline" size="sm" onClick={() => (setTeacherOpen(false), setWrongOnly(false), reviewId !== null ? setReviewId(null) : void load())}>
                {mode === 'listening' ? <Headphones /> : mode === 'vocab' ? <BookA /> : <BookOpen />}
                {mode === 'listening' ? '再听一次' : '再做一次'}
              </Button>
            </>
          }
          footer={
            planId ? (
              <TodayNext planId={planId} next={next} footer returnTo={returnTo ?? 'plan-detail'} onNavigate={onNavigate} doneLabel="查看今天的学习总结" onDone={() => onNavigate?.('today-summary', { planId, returnTo })} />
            ) : (
              <div className="flex justify-end">
                <Button size="lg" onClick={back}>
                  完成
                </Button>
              </div>
            )
          }
        />
        </div>
      )}

      {mode === 'vocab' ? (
        // 词汇理解：像答卷一样所有题一页，全英文，交卷后看对错与中文
        <div className="w-full">
          <VocabPractice
            questions={otherQuestions}
            forms={vocabForms}
            answers={answers}
            onAnswer={setAnswer}
            finished={finished}
            givenOf={(id) => resultOf(id)?.given ?? ''}
            wrongOnly={wrongOnly}
            isMissing={isMissing}
            domId={questionDomId}
          />
        </div>
      ) : listeningOnly ? (
        // 听力作答：题目一栏，播放条吸顶（随时能听）；题号在右侧答题卡
        <div className="flex w-full flex-col gap-4">
          <div className="sticky top-0 z-10 rounded-xl border bg-card/95 p-3 shadow-sm backdrop-blur">
            <ListeningPlayer player={listenPlayer} total={texts.length} slow={slow} onSlowChange={setSlow} voice={clip ? { value: voice, onChange: setVoice } : undefined} />
          </div>
          {clozeQuestions.length > 0 && (
            // 听句填空：只显示有空位的句子，听这一句，从词库里选词
            <section className="flex flex-col gap-3 rounded-xl border bg-card p-5">
              <h3 className="font-semibold">听句填空</h3>
              {[...new Set(clozeQuestions.map((q) => q.sentenceIndex ?? 0))]
                .sort((x, y) => x - y)
                .map((idx) => (
                  <div key={idx} className="flex items-start gap-2">
                    <SpeakButton variant="ghost" size="icon" className="shrink-0" label={`听第 ${idx + 1} 句`} {...sentenceSpeak(listenPlayer, idx)} />
                    <p className="pt-1.5 text-lg leading-loose">{renderSentence(idx)}</p>
                  </div>
                ))}
              {clozeCard(true)}
            </section>
          )}
          {questionsSection}
        </div>
      ) : (
      <div className="grid grid-cols-2 items-start gap-6">
        <section className="sticky top-0 flex flex-col gap-4 rounded-xl border bg-card p-6">
          <div className="flex items-center gap-2 select-none">
            <h2 className="flex-1 text-xl font-semibold">{showText ? passage.title : '听力'}</h2>
            {showText && (
              <div className="flex items-center gap-2">
                <Switch id="pp-zh" checked={showZh} onCheckedChange={setShowZh} disabled={!finished} />
                <Label htmlFor="pp-zh" className={cn(!finished && 'text-muted-foreground')} title={finished ? undefined : '提交后可查看'}>
                  <Languages className="size-4" />
                  译文
                </Label>
              </div>
            )}
          </div>
          {showText && <PassageReader sentences={passage.sentences} translation={showZh ? 'all' : 'off'} renderSentence={mode === 'reading' || finished ? renderSentence : undefined} />}
        </section>

        {questionsSection}
      </div>
      )}

      {sheet}

      {finished && teacherOpen && <AiTeacherPanel word={`「${passage.title}」的${MODE_LABEL[mode]}`} wordId={attemptChatId(attempt.id)} review onClose={() => setTeacherOpen(false)} />}

    </div>,
  );
};
