import React, { useMemo, useState } from 'react';
import { Check, CircleAlert, RotateCcw, X } from 'lucide-react';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { SpeakButton } from '@/components/SpeakButton';
import { useAudioPlayer } from '@/hooks/useAudioPlayer';
import { OptionList } from './OptionList';
import type { SheetGroup, SheetState } from './AnswerSheet';
import { cn } from '@/lib/utils';
import { targetSpans, tokenize, type TargetForms } from '@/utils/passage';
import type { PassageQuestion, VocabQuestionKind } from '@/types/passage';

/** 题干：全英文（练的是英文语境里的理解） */
const PROMPT: Record<Exclude<VocabQuestionKind, 'word_match'>, (word: string) => React.ReactNode> = {
  word_meaning: (w) => (
    <>
      What does <b>{w}</b> mean in this sentence?
    </>
  ),
  word_context: (w) => (
    <>
      In this sentence, <b>{w}</b> is closest in meaning to …
    </>
  ),
  word_synonym: (w) => (
    <>
      Which one can replace <b>{w}</b> without changing the meaning?
    </>
  ),
  word_fill: () => <>Choose the word that best completes the sentence.</>,
};

const letter = (i: number) => String.fromCharCode(65 + i);
/** 选词完成句子里的空 */
const BLANK = /_{3,}/;

/** 句子里把练的这个词（可以是变形、词组）标出来；选词完成句子：空的位置显示空格，锁定后填上答案 */
const MarkedSentence: React.FC<{ question: PassageQuestion; forms: TargetForms; locked: boolean }> = ({ question, forms, locked }) => {
  const sentence = question.stem;
  const word = question.word ?? '';
  const tokens = useMemo(() => tokenize(sentence), [sentence]);
  const marked = useMemo(() => targetSpans(tokens, [word], forms), [tokens, word, forms]);
  if (question.kind === 'word_fill') {
    const [before, ...rest] = sentence.split(BLANK);
    const answer = question.options[Number(question.answer)] ?? '';
    return (
      <>
        {before}
        <span className={cn('mx-0.5 inline-block min-w-16 border-b-2 px-1 text-center transition-colors', locked ? 'border-success font-semibold text-success' : 'border-muted-foreground/40')}>{locked ? answer : ' '}</span>
        {rest.join(' ')}
      </>
    );
  }
  return (
    <>
      {tokens.map((t, i) =>
        t.kind === 'word' && marked.has(t.index) ? (
          <mark key={i} className="rounded-sm bg-primary/15 px-0.5 font-semibold text-primary">
            {t.text}
          </mark>
        ) : (
          <React.Fragment key={i}>{t.text}</React.Fragment>
        )
      )}
    </>
  );
};

/** 对错徽章（与阅读理解题卡一致） */
const ResultBadge: React.FC<{ right: boolean; label?: string }> = ({ right, label }) =>
  right ? (
    <Badge className="shrink-0 bg-success-soft text-success">
      <Check />
      {label ?? '正确'}
    </Badge>
  ) : (
    <Badge variant="destructive" className="shrink-0">
      <X />
      {label ?? '错误'}
    </Badge>
  );

/** 解析（与阅读理解题卡一致：卡片里灰底一块） */
const Explanation: React.FC<{ children: React.ReactNode }> = ({ children }) => <div className="rounded-md bg-muted/40 px-3 py-2 text-sm text-muted-foreground select-text">{children}</div>;

/** 题号（与阅读理解题卡一致） */
const QuestionNo: React.FC<{ n: number }> = ({ n }) => (
  <span className="mt-0.5 flex size-6 shrink-0 items-center justify-center rounded-full bg-muted text-xs font-medium tabular-nums select-none">{n}</span>
);

/** 交卷时还没作答 */
const MissingHint = () => (
  <p className="flex items-center gap-1.5 text-sm text-destructive" role="alert">
    <CircleAlert className="size-4" />
    还没有作答
  </p>
);

interface QuestionViewProps {
  /** 题号 */
  n: number;
  /** DOM id（交卷时定位没作答的） */
  id?: string;
  missing?: boolean;
  question: PassageQuestion;
  forms: TargetForms;
  /** 选了哪个选项（下标字符串）；还没选为空 */
  value: string;
  /** 选定后锁住：标出对错，句子下面出现中文，下面是解析 */
  locked: boolean;
  onChoose?: (value: string) => void;
}

/** 一道四选一的词汇题：题干、句子（可朗读，锁定后句子下面出现中文）、四个选项、解析 */
const QuestionView: React.FC<QuestionViewProps> = ({ n, id, missing, question, forms, value, locked, onChoose }) => {
  const audio = useAudioPlayer();
  const kind = question.kind as Exclude<VocabQuestionKind, 'word_match'>;
  const correct = question.answer ?? '';
  // 选词完成句子：朗读填好的整句（锁定后才读，免得把答案读出来）
  const spoken = kind === 'word_fill' ? question.stem.replace(BLANK, question.options[Number(correct)] ?? '') : question.stem;
  return (
    <div id={id} className={cn('flex flex-col gap-4 rounded-xl border bg-card p-5', missing && 'border-destructive')} aria-invalid={missing || undefined}>
      <div className="flex items-start gap-2">
        <QuestionNo n={n} />
        <p className="min-w-0 flex-1 pt-0.5 text-sm text-muted-foreground">{PROMPT[kind]?.(question.word ?? '')}</p>
        {locked && <ResultBadge right={value === correct} label={value ? undefined : '没有作答'} />}
      </div>
      <div>
        <div className="flex items-start gap-2">
          <p className="min-w-0 flex-1 text-xl leading-relaxed select-text">
            <MarkedSentence question={question} forms={forms} locked={locked} />
          </p>
          {(kind !== 'word_fill' || locked) && <SpeakButton variant="ghost" size="icon" className="shrink-0" label="朗读这句" {...audio.speak(spoken, { kind: 'sentence' })} />}
        </div>
        {locked && question.stemZh && <p className="mt-1 text-sm text-muted-foreground select-text">{question.stemZh}</p>}
      </div>
      <OptionList options={question.options} value={value} answer={correct} locked={locked} onChoose={onChoose} />
      {missing && <MissingHint />}
      {locked && question.explanation && <Explanation>解析：{question.explanation}</Explanation>}
    </div>
  );
};

interface MatchBoardProps {
  n: number;
  id?: string;
  missing?: boolean;
  /** 同一组的词（每个词一道题，options 是共用的定义列表） */
  questions: PassageQuestion[];
  /** 每个词配的定义（题号 → 定义下标；没配为空） */
  given: (id: number) => string;
  locked: boolean;
  /** 配上 / 挪走（value 为空是取消） */
  onAssign?: (id: number, value: string) => void;
}

/** 配对题的讲解形如「word」是「中文意思」。——取出中文意思放在词下面 */
const meaningOf = (q: PassageQuestion) => q.explanation?.match(/是「(.+?)」/)?.[1] ?? q.explanation ?? '';

/**
 * 词义配对：左边是词，右边是打乱的英文定义（可能多一两条对不上任何词的）。点一个词再点一条定义配上；一条定义只能配一个词，
 * 再配给别的词时从原来的词上挪走；都配好了点「核对」。核对后对错标在词上（配错的划掉、写上正确的字母，与选词填空的结果一致），
 * 词下面写中文意思，定义旁写出它属于哪个词。
 */
const MatchBoard: React.FC<MatchBoardProps> = ({ n, id, missing, questions, given, locked, onAssign }) => {
  const definitions = questions[0]?.options ?? [];
  const [selected, setSelected] = useState<number | null>(questions[0]?.id ?? null);
  const valueOf = given;
  const pickedBy = (def: string) => questions.find((q) => valueOf(q.id) === def);
  const ownerOf = (def: string) => questions.find((q) => q.answer === def);
  const rightCount = questions.filter((q) => given(q.id) === q.answer).length;

  const assign = (def: string) => {
    if (locked || selected === null) return;
    // 一条定义只配一个词：从原来的词上挪走
    const before = pickedBy(def);
    if (before && before.id !== selected) onAssign?.(before.id, '');
    onAssign?.(selected, def);
    // 自动选中下一个还没配的词
    setSelected(questions.find((q) => q.id !== selected && q.id !== before?.id && !valueOf(q.id))?.id ?? null);
  };

  return (
    <div id={id} className={cn('flex flex-col gap-4 rounded-xl border bg-card p-5', missing && 'border-destructive')} aria-invalid={missing || undefined}>
      <div className="flex items-start gap-2">
        <QuestionNo n={n} />
        <p className="min-w-0 flex-1 pt-0.5 text-sm text-muted-foreground">Match each word with its definition.</p>
        {locked && <ResultBadge right={rightCount === questions.length} label={`${rightCount} / ${questions.length}`} />}
      </div>
      <div className="grid grid-cols-[minmax(0,2fr)_minmax(0,5fr)] gap-4">
        <div className="flex flex-col gap-1.5">
          {questions.map((q) => {
            const v = valueOf(q.id);
            const right = locked && v === q.answer;
            const wrong = locked && v !== q.answer;
            return (
              <button
                key={q.id}
                type="button"
                disabled={locked}
                onClick={() => setSelected(q.id)}
                aria-pressed={selected === q.id}
                className={cn(
                  'flex items-start gap-2 rounded-md border px-3 py-2 text-left transition-colors',
                  !locked && 'hover:bg-muted/60',
                  !locked && selected === q.id && 'border-primary bg-accent/50',
                  right && 'border-success/40 bg-success-soft',
                  wrong && 'border-destructive/40 bg-destructive/10'
                )}
              >
                <span className="min-w-0 flex-1">
                  <span className="block truncate font-medium">{q.word ?? q.stem}</span>
                  {locked && meaningOf(q) && <span className="block text-xs text-muted-foreground">{meaningOf(q)}</span>}
                </span>
                <span className="shrink-0 text-sm tabular-nums">
                  {wrong ? (
                    <>
                      {v && <span className="mr-1 text-destructive line-through">{letter(Number(v))}</span>}
                      <span className="font-medium text-success">{letter(Number(q.answer))}</span>
                    </>
                  ) : (
                    <span className={cn('text-muted-foreground', v && !locked && 'font-medium text-primary', right && 'font-medium text-success')}>{v ? letter(Number(v)) : '—'}</span>
                  )}
                </span>
              </button>
            );
          })}
        </div>
        <div className="flex flex-col gap-1.5">
          {definitions.map((d, i) => {
            const v = String(i);
            const by = pickedBy(v);
            const owner = locked ? ownerOf(v) : undefined;
            return (
              <button
                key={i}
                type="button"
                disabled={locked}
                onClick={() => assign(v)}
                className={cn('flex items-start gap-2.5 rounded-md border px-3 py-2 text-left transition-colors', !locked && 'hover:bg-muted/60', by && !locked && 'bg-muted/60')}
              >
                <span className="text-muted-foreground tabular-nums">{letter(i)}.</span>
                <span className="min-w-0 flex-1">{d}</span>
                {!locked && by && <span className="shrink-0 text-xs text-primary">{by.word}</span>}
                {owner && <span className="shrink-0 text-xs text-muted-foreground">{owner.word}</span>}
              </button>
            );
          })}
        </div>
      </div>
      {missing && <MissingHint />}
      {!locked && (
        <div className="flex items-center justify-end">
          <Button
            variant="ghost"
            size="sm"
            disabled={questions.every((q) => !valueOf(q.id))}
            onClick={() => {
              questions.forEach((q) => onAssign?.(q.id, ''));
              setSelected(questions[0]?.id ?? null);
            }}
          >
            <RotateCcw />
            重来
          </Button>
        </div>
      )}
    </div>
  );
};

/** 一步：一道四选一，或一组配对 */
type Step = { kind: 'single'; question: PassageQuestion } | { kind: 'match'; questions: PassageQuestion[] };

/** 把题目排成步骤：连着的、定义列表相同的配对题合成一组 */
function stepsOf(questions: PassageQuestion[]): Step[] {
  const steps: Step[] = [];
  for (const q of questions) {
    const last = steps[steps.length - 1];
    if (q.kind === 'word_match') {
      if (last?.kind === 'match' && last.questions[0].options.join('\n') === q.options.join('\n')) last.questions.push(q);
      else steps.push({ kind: 'match', questions: [q] });
    } else steps.push({ kind: 'single', question: q });
  }
  return steps;
}

export interface VocabPracticeProps {
  questions: PassageQuestion[];
  /** 这篇的词汇写法（词组拆开用时按它标出） */
  forms: TargetForms;
  answers: Record<number, string>;
  onAnswer: (id: number, value: string) => void;
  /** 提交过了：逐题回顾 */
  finished: boolean;
  /** 提交后每题选了什么 */
  givenOf: (id: number) => string;
  /** 回顾时只看做错的（配对一组里有错就显示这一组） */
  wrongOnly?: boolean;
  /** 交卷时还没作答的题（标红） */
  isMissing: (id: number) => boolean;
  /** 题的 DOM id（交卷时定位第一道没作答的） */
  domId: (id: number) => string;
}

/** 题型名（答题卡分组） */
const KIND_TITLE: Record<VocabQuestionKind, string> = {
  word_match: '词义配对',
  word_meaning: '看词选释义',
  word_context: '这句里的意思',
  word_synonym: '近义替换',
  word_fill: '选词完成句子',
};

/** 配对一组在页面上的位置：这组里第一个还没配的词（交卷时定位它） */
const matchDomId = (questions: PassageQuestion[], given: (id: number) => string, domId: (id: number) => string) =>
  domId((questions.find((q) => !given(q.id)) ?? questions[0]).id);

/** 答题卡：一步一格（配对一组算一格），连着的同一题型一组；题号与题卡一致 */
export function vocabSheetGroups(
  questions: PassageQuestion[],
  { finished, given, isMissing, domId }: { finished: boolean; given: (id: number) => string; isMissing: (id: number) => boolean; domId: (id: number) => string }
): SheetGroup[] {
  const groups: SheetGroup[] = [];
  stepsOf(questions).forEach((s, i) => {
    const qs = s.kind === 'single' ? [s.question] : s.questions;
    const kind = qs[0].kind as VocabQuestionKind;
    const state: SheetState = finished
      ? qs.some((q) => given(q.id) !== q.answer)
        ? 'wrong'
        : 'right'
      : qs.some((q) => isMissing(q.id))
        ? 'missing'
        : qs.every((q) => given(q.id))
          ? 'done'
          : 'todo';
    const item = { key: String(qs[0].id), n: i + 1, domId: s.kind === 'single' ? domId(s.question.id) : matchDomId(qs, given, domId), state };
    const title = KIND_TITLE[kind] ?? '题目';
    const last = groups[groups.length - 1];
    if (last?.title === title) last.items.push(item);
    else groups.push({ title, items: [item] });
  });
  return groups;
}

/**
 * 词汇理解（D66 / D74）：像答卷一样，所有题在一页上，全英文，题卡样式与阅读理解一致；四选一点选（可以改），
 * 配对点词再点定义；都答完在右侧答题卡上一起提交。提交后同一页标出对错、句子下面出现中文、下面是解析。
 */
export const VocabPractice: React.FC<VocabPracticeProps> = ({ questions, forms, answers, onAnswer, finished, givenOf, wrongOnly = false, isMissing, domId }) => {
  const steps = useMemo(() => stepsOf(questions), [questions]);
  if (steps.length === 0) return <p className="text-center text-sm text-muted-foreground">这套题没有题目</p>;

  const given = finished ? givenOf : (id: number) => answers[id] ?? '';
  const render = (s: Step, n: number) =>
    s.kind === 'single' ? (
      <QuestionView
        key={s.question.id}
        n={n}
        id={domId(s.question.id)}
        missing={!finished && isMissing(s.question.id)}
        question={s.question}
        forms={forms}
        value={given(s.question.id)}
        locked={finished}
        onChoose={(v) => onAnswer(s.question.id, v)}
      />
    ) : (
      <MatchBoard
        key={s.questions[0].id}
        n={n}
        // 交卷时定位到这组里第一个还没配的词（它就是这组的位置）
        id={matchDomId(s.questions, given, domId)}
        missing={!finished && s.questions.some((q) => isMissing(q.id))}
        questions={s.questions}
        given={given}
        locked={finished}
        onAssign={onAnswer}
      />
    );
  const wrong = (s: Step) => (s.kind === 'single' ? [s.question] : s.questions).some((q) => givenOf(q.id) !== q.answer);

  return <div className="flex flex-col gap-4">{steps.map((s, i) => (!finished || !wrongOnly || wrong(s) ? render(s, i + 1) : null))}</div>;
};
