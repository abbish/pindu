import React from 'react';
import { Lightbulb } from 'lucide-react';
import { cn } from '@/lib/utils';
import type { ExamAnswerView, ExamResponseView, PaperGroup, PaperItem, ResponseFeedback } from '@/types/exam';
import { ChoiceList } from './ChoiceList';
import { ExamMarkdown } from './ExamMarkdown';
import { GroupHeader } from './GroupView';
import { ItemNumber, MatchBank, itemDomId } from './ItemViews';
import { RecordingPlayer } from './RecordingPlayer';
import { ExamFigure } from './ExamFigure';
import { answerText, formatScore, itemsByBlank, orderedSegments, responseText, scoreState, selectOptions, splitBlanks } from './paper';

export interface ReviewGroupProps {
  attemptId: number;
  /** 成绩已出：这时还没分数的题是没评上（按 0 分算），不再显示「评分中」 */
  graded?: boolean;
  /** 所在部分的标题：题组名称和它一样时不再显示 */
  sectionTitle?: string;
  group: PaperGroup;
  numbers: Map<number, string>;
  responseOf: (itemId: number) => ExamResponseView | undefined;
  answerOf: (itemId: number) => ExamAnswerView | undefined;
}

const SCORE_CLASS = {
  full: 'bg-success-soft text-success',
  partial: 'bg-warning-soft text-warning',
  zero: 'bg-destructive/10 text-destructive',
  pending: 'bg-muted text-muted-foreground',
} as const;

/** 一道题的得分：没作答按 0 分、满分取题组的分值；成绩出了还没分数的是没评上 */
const ScoreTag: React.FC<{ view: ExamResponseView | undefined; points: number; graded: boolean }> = ({ view, points, graded }) => {
  const score = view ? view.score : 0;
  const max = view?.maxScore ?? points;
  const unscored = !!view && view.score == null;
  const state = unscored ? (graded ? 'zero' : 'pending') : scoreState(score ?? 0, max);
  return (
    <span className={cn('shrink-0 rounded-md px-2 py-0.5 text-xs font-medium tabular-nums select-none', SCORE_CLASS[state])}>
      {unscored ? (graded ? '没评上' : '评分中') : `${formatScore(score ?? 0)} / ${formatScore(max)} 分`}
    </span>
  );
};

/** 解析 */
const Explanation: React.FC<{ text: string | null | undefined }> = ({ text }) =>
  text ? (
    <p className="flex gap-2 rounded-md bg-muted/50 px-3 py-2 text-sm text-muted-foreground select-text">
      <Lightbulb className="mt-0.5 size-4 shrink-0" />
      <span className="min-w-0 flex-1 whitespace-pre-line">{text}</span>
    </p>
  ) : null;

/** 「你的作答 / 标准答案」两行 */
const AnswerLines: React.FC<{ mine: string; correct: string; right: boolean }> = ({ mine, correct, right }) => (
  <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1 text-sm">
    <dt className="text-muted-foreground select-none">你的作答</dt>
    <dd className={cn('select-text', !mine ? 'text-muted-foreground' : right ? 'text-success' : 'text-destructive')}>{mine || '没有作答'}</dd>
    {!right && correct && (
      <>
        <dt className="text-muted-foreground select-none">正确答案</dt>
        <dd className="text-success select-text">{correct}</dd>
      </>
    )}
  </dl>
);

/** 填空按意思判的评语：只有一个「答案」维度，分数已在题号旁，只留评语与正确写法；没有评语时不显示 */
const fillFeedback = (feedback: ResponseFeedback | null | undefined): ResponseFeedback | null =>
  feedback?.comment || feedback?.suggestion ? { ...feedback, criteria: [] } : null;

/** 书面 / 口头作答的评语：各维度分、评语、改进示例、转写、发音分 */
const FeedbackView: React.FC<{ feedback: ResponseFeedback | null | undefined }> = ({ feedback }) => {
  if (!feedback) return null;
  return (
    <div className="flex flex-col gap-3 rounded-lg border bg-muted/30 px-4 py-3 text-sm">
      {(feedback.criteria.length > 0 || feedback.pronunciation != null) && (
        <div className="flex flex-wrap gap-2">
          {feedback.criteria.map((c) => (
            <span key={c.name} className="rounded-md border bg-background px-2 py-1 tabular-nums">
              {c.name} <span className="font-medium">{formatScore(c.score)}</span>
              <span className="text-muted-foreground"> / {formatScore(c.max)}</span>
            </span>
          ))}
          {feedback.pronunciation != null && (
            <span className="rounded-md border bg-background px-2 py-1 tabular-nums">
              发音 <span className="font-medium">{Math.round(feedback.pronunciation)}</span>
              <span className="text-muted-foreground"> / 100</span>
            </span>
          )}
        </div>
      )}
      {feedback.transcript && (
        <div className="space-y-1">
          <div className="text-xs text-muted-foreground select-none">听到你说的</div>
          <p className="select-text">{feedback.transcript}</p>
        </div>
      )}
      {feedback.comment && (
        <div className="space-y-1">
          <div className="text-xs text-muted-foreground select-none">评语</div>
          <ExamMarkdown text={feedback.comment} className="text-sm" />
        </div>
      )}
      {feedback.suggestion && (
        <div className="space-y-1">
          <div className="text-xs text-muted-foreground select-none">改进示例</div>
          <ExamMarkdown text={feedback.suggestion} className="text-sm" />
        </div>
      )}
    </div>
  );
};

const ItemShell: React.FC<{ item: PaperItem; n: string | undefined; view: ExamResponseView | undefined; points: number; graded: boolean; figureInside?: boolean; children: React.ReactNode }> = ({ item, n, view, points, graded, figureInside, children }) => (
  <div id={itemDomId(item.id)} className="flex scroll-mt-24 items-start gap-3">
    <ItemNumber n={n} className="mt-0.5" />
    <div className="flex min-w-0 flex-1 flex-col gap-2">
      {item.figure && !figureInside && <ExamFigure figure={item.figure} />}
      {children}
    </div>
    <ScoreTag view={view} points={points} graded={graded} />
  </div>
);

/** 交卷后逐题回看一组题：学习者的作答、得分、标准答案与解析；写作 / 口语看评语 */
export const ReviewGroup: React.FC<ReviewGroupProps> = ({ attemptId, graded = false, sectionTitle, group, numbers, responseOf, answerOf }) => {
  const params = group.params;
  const isFull = (id: number) => {
    const v = responseOf(id);
    return v?.score != null && v.maxScore != null && v.score >= v.maxScore;
  };
  /** 空位里显示作答（对绿错红）与正确答案；withId：版式里的空位，答题卡点题号跳到这里 */
  // 每题一句的填空：题号已在左边，空位里不再标（版式里的空位要标）
  const blankChip = (itemId: number, withId = true, numbered = withId) => {
    const view = responseOf(itemId);
    const item = group.items.find((i) => i.id === itemId);
    const mine = item ? responseText(params, item.content, view?.response) : '';
    const correct = item ? answerText(params, item.content, answerOf(itemId)?.answer) : '';
    const right = isFull(itemId);
    // 按意思判的问答题：评分中、得了部分分的不划掉
    const state = view && mine ? (view.score == null ? (graded ? 'zero' : 'pending') : scoreState(view.score, view.maxScore)) : 'zero';
    const chipClass = !mine
      ? 'bg-muted text-muted-foreground'
      : right
        ? 'bg-success-soft text-success'
        : state === 'partial'
          ? 'bg-warning-soft text-warning'
          : state === 'pending'
            ? 'bg-muted text-foreground'
            : 'bg-destructive/10 text-destructive line-through decoration-destructive/50';
    return (
      <span id={withId ? itemDomId(itemId) : undefined} className="inline-flex scroll-mt-24 items-baseline gap-1 align-baseline">
        {numbered && <ItemNumber n={numbers.get(itemId)} className="h-5 min-w-5 self-center text-[11px]" />}
        <span className={cn('rounded px-1.5 font-medium', chipClass)}>{mine || '未答'}</span>
        {!right && correct && <span className="rounded bg-success-soft px-1.5 font-medium text-success">{correct}</span>}
      </span>
    );
  };

  let body: React.ReactNode;
  if (params.prototype === 'fill') {
    const byBlank = itemsByBlank(group.items);
    const chip = (n: number, withId = true) => {
      const item = byBlank.get(n);
      return item ? blankChip(item.id, withId) : <span className="text-muted-foreground">____</span>;
    };
    body = (
      <div className="flex flex-col gap-4">
        {params.layout && (
          <div className="rounded-lg border bg-card px-5 py-4 leading-loose">
            <ExamMarkdown text={params.layout} renderBlank={(n) => chip(n)} />
          </div>
        )}
        {params.layout
          ? group.items.map((item) => {
              const explanation = answerOf(item.id)?.explanation;
              const feedback = fillFeedback(responseOf(item.id)?.feedback);
              return explanation || feedback ? (
                <div key={item.id} className="flex items-start gap-2">
                  <ItemNumber n={numbers.get(item.id)} className="mt-1.5" />
                  <div className="min-w-0 flex-1 space-y-2">
                    <FeedbackView feedback={feedback} />
                    <Explanation text={explanation} />
                  </div>
                </div>
              ) : null;
            })
          : group.items.map((item) => {
              if (item.content.prototype !== 'fill') return null;
              const text = item.content.text;
              return (
                <ItemShell graded={graded} key={item.id} item={item} n={numbers.get(item.id)} view={responseOf(item.id)} points={group.points}>
                  {text ? (
                    <p className="leading-loose select-text">
                      {splitBlanks(text).map((part, j) => (part.kind === 'text' ? <React.Fragment key={j}>{part.text}</React.Fragment> : <React.Fragment key={j}>{chip(part.n, false)}</React.Fragment>))}
                    </p>
                  ) : (
                    blankChip(item.id, false)
                  )}
                  <FeedbackView feedback={fillFeedback(responseOf(item.id)?.feedback)} />
                  <Explanation text={answerOf(item.id)?.explanation} />
                </ItemShell>
              );
            })}
      </div>
    );
  } else {
    body = (
      <div className="flex flex-col gap-5">
        {params.prototype === 'match' && <MatchBank bank={params.bank} />}
        {group.items.map((item) => {
          const view = responseOf(item.id);
          const answer = answerOf(item.id);
          const content = item.content;
          const right = isFull(item.id);
          let detail: React.ReactNode = null;
          if (content.prototype === 'select' && params.prototype === 'select') {
            const chosen = view?.response.prototype === 'select' ? view.response.chosen : [];
            const correct = answer?.answer.prototype === 'select' ? answer.answer.correct : [];
            detail = (
              <>
                <p className="select-text">{content.stem}</p>
                {item.figure && <ExamFigure figure={item.figure} />}
                <ChoiceList options={selectOptions(params, content)} chosen={chosen} multi={params.multi} inline={params.options.length > 0} correct={correct} />
                {chosen.length === 0 && <p className="text-sm text-muted-foreground">没有作答</p>}
              </>
            );
          } else if (content.prototype === 'match') {
            detail = (
              <>
                <p className="select-text">{content.prompt}</p>
                <AnswerLines mine={responseText(params, content, view?.response)} correct={answerText(params, content, answer?.answer)} right={right} />
              </>
            );
          } else if (content.prototype === 'order') {
            const mine = view?.response.prototype === 'order' ? orderedSegments(content.segments, view.response.order) : [];
            const correct = answer?.answer.prototype === 'order' ? orderedSegments(content.segments, answer.answer.order) : [];
            detail = (
              <div className="grid grid-cols-2 gap-4 text-sm">
                <div className="space-y-1">
                  <div className="text-xs text-muted-foreground select-none">你的顺序</div>
                  {mine.length > 0 ? (
                    <ol className="list-decimal space-y-0.5 pl-5 select-text">
                      {mine.map((s, i) => (
                        <li key={i} className={cn(correct[i] === s ? 'text-success' : 'text-destructive')}>
                          {s}
                        </li>
                      ))}
                    </ol>
                  ) : (
                    <p className="text-muted-foreground">没有作答</p>
                  )}
                </div>
                {!right && (
                  <div className="space-y-1">
                    <div className="text-xs text-muted-foreground select-none">正确顺序</div>
                    <ol className="list-decimal space-y-0.5 pl-5 select-text">
                      {correct.map((s, i) => (
                        <li key={i}>{s}</li>
                      ))}
                    </ol>
                  </div>
                )}
              </div>
            );
          } else if (content.prototype === 'write') {
            const text = view?.response.prototype === 'write' ? view.response.text : '';
            const reference = answer?.reference ?? content.reference;
            detail = (
              <>
                <ExamMarkdown text={content.prompt} />
                {text ? <p className="rounded-lg border bg-background px-4 py-3 whitespace-pre-wrap select-text">{text}</p> : <p className="text-sm text-muted-foreground">没有作答</p>}
                <FeedbackView feedback={view?.feedback} />
                {reference && (
                  <details className="rounded-lg border px-4 py-2 text-sm">
                    <summary className="cursor-default py-1 text-muted-foreground select-none">参考范文</summary>
                    <ExamMarkdown text={reference} className="pt-2 pb-1" />
                  </details>
                )}
              </>
            );
          } else if (content.prototype === 'speak') {
            const hasFile = view?.response.prototype === 'speak' && Boolean(view.response.file);
            const transcript = view?.response.prototype === 'speak' ? view.response.transcript : null;
            const feedback = view?.feedback ?? null;
            detail = (
              <>
                <ExamMarkdown text={content.prompt} />
                {content.text && <p className="rounded-lg border bg-card px-4 py-3 select-text">{content.text}</p>}
                {hasFile ? <RecordingPlayer attemptId={attemptId} itemId={item.id} /> : <p className="text-sm text-muted-foreground">没有录音</p>}
                <FeedbackView feedback={feedback && !feedback.transcript && transcript ? { ...feedback, transcript } : feedback} />
              </>
            );
          }
          return (
            <ItemShell graded={graded} key={item.id} item={item} n={numbers.get(item.id)} view={view} points={group.points} figureInside={content.prototype === 'select'}>
              {detail}
              <Explanation text={answer?.explanation} />
            </ItemShell>
          );
        })}
      </div>
    );
  }

  return (
    <section className="flex flex-col gap-4 rounded-xl border bg-card p-5">
      <GroupHeader group={group} numbers={numbers} sectionTitle={sectionTitle} />
      {body}
    </section>
  );
};
