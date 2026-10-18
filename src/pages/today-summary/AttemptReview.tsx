import React, { useState } from 'react';
import { BookA, BookOpen, Check, Headphones, X } from 'lucide-react';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card } from '@/components/ui/card';
import { cn } from '@/lib/utils';
import { formatDuration } from '@/utils/datetime';
import { attemptPercent, gradeOf } from '@/utils/practiceGrade';
import { answerText } from '@/utils/todaySummary';
import type { PassageAttempt, PassageMode, PassageQuestion } from '@/types/passage';

const MODE_ICON: Record<PassageMode, React.ComponentType<{ className?: string }>> = { reading: BookOpen, listening: Headphones, vocab: BookA };

/** 一道题回顾：题目、你的答案、正确答案、解析（开放题是评分与评语） */
const QuestionRow: React.FC<{ index: number; q: PassageQuestion; given: string; correct: boolean | null; score?: number | null; feedback?: string | null; answer?: string }> = ({
  index,
  q,
  given,
  correct,
  score,
  feedback,
  answer,
}) => (
  <div className="flex gap-3 px-5 py-3.5">
    <span className={cn('mt-0.5 flex size-5 shrink-0 items-center justify-center rounded-full text-xs', correct === false ? 'bg-destructive/10 text-destructive' : 'bg-success-soft text-success')}>
      {correct === false ? <X className="size-3" /> : <Check className="size-3" />}
    </span>
    <div className="min-w-0 flex-1 space-y-1 text-sm">
      <p className="select-text">
        <span className="mr-1.5 text-muted-foreground tabular-nums">{index}.</span>
        {q.word && <span className="mr-1.5 font-semibold">{q.word}</span>}
        {q.stem}
      </p>
      {q.kind === 'open' ? (
        <p className="text-muted-foreground select-text">
          你的回答：{given || '没有作答'}
          {score != null && <span className="ml-2 tabular-nums">· {score} / 4 分</span>}
        </p>
      ) : (
        <p className="select-text">
          <span className={cn(correct === false ? 'text-destructive line-through' : 'text-success')}>{answerText(q, given)}</span>
          {correct === false && <span className="ml-3 text-success">正确答案：{answer ?? answerText(q, q.answer)}</span>}
        </p>
      )}
      {(feedback || q.explanation) && <p className="text-muted-foreground select-text">{feedback ?? q.explanation}</p>}
    </div>
  </div>
);

export interface AttemptReviewProps {
  label: string;
  mode: PassageMode;
  attempt: PassageAttempt;
  questions: PassageQuestion[];
  /** 开放题没评上分时重新评分 */
  onRegrade?: () => Promise<void>;
}

/**
 * 今天的学习总结里一套题的回顾（D80）：成绩与等级（AI 老师点评针对今天的全部练习，在总结卡片上）；默认列出做错的题（题目、你的答案、正确答案、解析），
 * 「看全部」展开答对的。
 */
export const AttemptReview: React.FC<AttemptReviewProps> = ({ label, mode, attempt, questions, onRegrade }) => {
  const [showAll, setShowAll] = useState(false);
  const [regrading, setRegrading] = useState(false);
  const Icon = MODE_ICON[mode];
  const percent = attemptPercent(attempt);
  const grade = gradeOf(percent);
  const rows = questions.map((q) => {
    if (q.kind === 'cloze') {
      const r = attempt.clozeResults.find((x) => x.questionId === q.id);
      return { q, given: r?.given ?? '', correct: r?.correct ?? false, answer: r?.answer };
    }
    const r = attempt.questionResults.find((x) => x.questionId === q.id);
    const correct = q.kind === 'open' ? (r?.score != null ? r.score >= 4 : null) : (r?.correct ?? false);
    return { q, given: r?.given ?? '', correct, score: r?.score, feedback: r?.feedback };
  });
  const wrong = rows.filter((r) => r.correct === false || (r.q.kind === 'open' && r.score != null && r.score < 4));
  const shown = showAll ? rows : wrong;
  return (
    <Card className="gap-0 p-0">
      <div className="flex items-center gap-3 border-b px-5 py-3.5">
        <Icon className="size-5 shrink-0 text-muted-foreground" />
        <span className="min-w-0 flex-1 truncate font-medium">{label}</span>
        <span className="text-sm text-muted-foreground tabular-nums">
          {attempt.objectiveTotal > 0 ? `答对 ${attempt.objectiveCorrect} / ${attempt.objectiveTotal} · ` : ''}{formatDuration(attempt.activeTime)}
        </span>
        <span className={cn('flex size-8 shrink-0 items-center justify-center rounded-lg text-sm font-bold', grade.className)} title={grade.description}>
          {grade.level}
        </span>
      </div>
      {attempt.gradingError && (
        <div className="flex items-center gap-2 border-b px-5 py-2 text-sm text-warning">
          <span className="min-w-0 flex-1">{attempt.gradingError}</span>
          {onRegrade && (
            <Button
              variant="outline"
              size="sm"
              className="h-7"
              disabled={regrading}
              onClick={async () => {
                setRegrading(true);
                await onRegrade();
                setRegrading(false);
              }}
            >
              重新评分
            </Button>
          )}
        </div>
      )}
      <div className="divide-y">
        {shown.map((r) => (
          <QuestionRow key={r.q.id} index={rows.indexOf(r) + 1} {...r} />
        ))}
        {shown.length === 0 && <p className="px-5 py-4 text-sm text-muted-foreground">全部答对了</p>}
      </div>
      {rows.length > wrong.length && (
        <div className="flex items-center justify-between border-t px-5 py-2.5 text-sm text-muted-foreground">
          <span>
            {wrong.length > 0 ? `做错 ${wrong.length} 题` : ''}
            {wrong.length > 0 && !showAll && <Badge variant="secondary" className="ml-2 font-normal">其余 {rows.length - wrong.length} 题答对了</Badge>}
          </span>
          <Button variant="ghost" size="sm" onClick={() => setShowAll(!showAll)}>
            {showAll ? '只看错题' : '看全部'}
          </Button>
        </div>
      )}
    </Card>
  );
};
