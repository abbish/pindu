import React from 'react';
import { Loader2 } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Progress } from '@/components/ui/progress';
import { InlineError } from '@/components/InlineError';
import { cn } from '@/lib/utils';

/** 答题卡上的一格：todo 没答 / done 已答 / missing 交卷时还没答 / right、wrong 交卷后的对错 */
export type SheetState = 'todo' | 'done' | 'missing' | 'right' | 'wrong';

export interface SheetItem {
  key: string;
  /** 题号（与题卡上的一致） */
  n: number;
  /** 点了跳到哪道题 */
  domId: string;
  state: SheetState;
}

/** 一种题型一组 */
export interface SheetGroup {
  title: string;
  items: SheetItem[];
}

export interface AnswerSheetProps {
  groups: SheetGroup[];
  answered: number;
  total: number;
  finished: boolean;
  submitting?: boolean;
  submitError?: { title: string; message: string } | null;
  onSubmit?: () => void;
  /** 交卷后放在答题卡底部的操作（如「只看错题」） */
  footer?: React.ReactNode;
  /** 放在题号上面的内容（如听力的播放条） */
  header?: React.ReactNode;
}

const CELL: Record<SheetState, string> = {
  todo: 'bg-background text-muted-foreground',
  done: 'border-primary bg-primary text-primary-foreground',
  missing: 'border-destructive text-destructive',
  right: 'border-success/40 bg-success-soft text-success',
  wrong: 'border-destructive/40 bg-destructive/10 text-destructive',
};

/** 跳到某道题（题卡在页面中间） */
export const scrollToQuestion = (domId: string) => document.getElementById(domId)?.scrollIntoView({ behavior: 'smooth', block: 'center' });

/**
 * 做题页右侧的答题卡（阅读、听力、词汇理解共用）：跟着页面固定在右边，按题型列出题号——答过的点亮、
 * 交卷时没答的标红、交卷后标出对错，点题号跳到那道题；下面是进度和「提交」。像纸质考试的答题卡一样，
 * 题目再多也能一眼看到还剩哪几道、随时提交。
 */
export const AnswerSheet: React.FC<AnswerSheetProps> = ({ groups, answered, total, finished, submitting = false, submitError, onSubmit, footer, header }) => {
  const right = groups.flatMap((g) => g.items).filter((i) => i.state === 'right').length;
  const wrong = groups.flatMap((g) => g.items).filter((i) => i.state === 'wrong').length;
  return (
    <aside className="sticky top-6 flex max-h-[calc(100svh-7rem)] flex-col gap-4 rounded-xl border bg-card p-4" aria-label="答题卡">
      {header}
      <div className="flex items-baseline justify-between gap-2">
        <h2 className="font-semibold">答题卡</h2>
        <span className="text-sm text-muted-foreground tabular-nums">
          {finished ? (
            <>
              <span className="text-success">对 {right}</span> · <span className="text-destructive">错 {wrong}</span>
            </>
          ) : (
            `已答 ${answered} / ${total}`
          )}
        </span>
      </div>
      {!finished && <Progress value={total > 0 ? (answered / total) * 100 : 0} className="h-1.5" />}
      <div className="-mx-1 flex min-h-0 flex-col gap-3 overflow-y-auto px-1">
        {groups.map((g) => (
          <section key={g.title} className="flex flex-col gap-2">
            <h3 className="text-xs text-muted-foreground">{g.title}</h3>
            <div className="grid grid-cols-5 gap-1.5">
              {g.items.map((it) => (
                <button
                  key={it.key}
                  type="button"
                  onClick={() => scrollToQuestion(it.domId)}
                  className={cn('h-8 rounded-md border text-sm tabular-nums transition-colors hover:border-primary', CELL[it.state])}
                  aria-label={`第 ${it.n} 题${{ todo: '', done: '（已作答）', missing: '（还没作答）', right: '（正确）', wrong: '（错误）' }[it.state]}`}
                >
                  {it.n}
                </button>
              ))}
            </div>
          </section>
        ))}
      </div>
      {submitError && <InlineError title={submitError.title}>{submitError.message}</InlineError>}
      {!finished && onSubmit && (
        // 尺寸固定、不做过渡：提交中切换文字与禁用态时 WebKit 不会留下上一个状态的残影
        <Button size="lg" className="w-full transition-none" onClick={onSubmit} disabled={submitting}>
          {submitting && <Loader2 className="animate-spin" />}
          {submitting ? '正在判分…' : '提交'}
        </Button>
      )}
      {finished && footer}
    </aside>
  );
};
