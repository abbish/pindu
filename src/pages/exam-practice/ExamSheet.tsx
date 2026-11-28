import React from 'react';
import { Progress } from '@/components/ui/progress';
import { cn } from '@/lib/utils';

/**
 * 答题卡一格：todo 没答 / done 已答 / locked 时间到了还没答；
 * 交卷后 right 满分 / partial 部分得分 / wrong 没得分 / pending 还没评分（写作、口语评分中）
 */
export type ExamCellState = 'todo' | 'done' | 'locked' | 'right' | 'partial' | 'wrong' | 'pending';

export interface ExamSheetSection {
  id: number;
  title: string;
  /** 正在作答的部分 */
  current?: boolean;
  /** 标题后的小字（「时间到」「12 / 20」） */
  note?: string;
  /** n：显示的题号（原题号或连续编号） */
  items: { id: number; n: string; state: ExamCellState }[];
}

export interface ExamSheetProps {
  sections: ExamSheetSection[];
  /** 标题行右边（已答 n / m、总分） */
  summary?: React.ReactNode;
  /** 作答中显示进度条 */
  progress?: number | null;
  /** 点题号：跳到那道题（在别的部分时先切过去） */
  onJump: (sectionIndex: number, itemId: number) => void;
  /** 点部分标题：切到那一部分 */
  onSection?: (sectionIndex: number) => void;
  /** 底部：交卷按钮与错误 */
  footer?: React.ReactNode;
}

const CELL: Record<ExamCellState, string> = {
  todo: 'bg-background text-muted-foreground',
  done: 'border-primary bg-primary text-primary-foreground',
  locked: 'border-dashed bg-muted text-muted-foreground',
  right: 'border-success/40 bg-success-soft text-success',
  partial: 'border-warning/40 bg-warning-soft text-warning',
  wrong: 'border-destructive/40 bg-destructive/10 text-destructive',
  pending: 'border-dashed bg-background text-muted-foreground',
};

const STATE_LABEL: Record<ExamCellState, string> = {
  todo: '',
  done: '（已作答）',
  locked: '（时间到了，没有作答）',
  right: '（满分）',
  partial: '（部分得分）',
  wrong: '（没得分）',
  pending: '（评分中）',
};

/**
 * 模拟考试的答题卡（右侧固定）：按部分分组的题号，答过的点亮；点题号跳过去（在别的部分时先切到那一部分），
 * 交卷后标出得分情况。样式与短文练习的答题卡一致，多了按部分切换。
 */
export const ExamSheet: React.FC<ExamSheetProps> = ({ sections, summary, progress, onJump, onSection, footer }) => (
  <aside className="sticky top-6 flex max-h-[calc(100svh-7rem)] flex-col gap-4 rounded-xl border bg-card p-4 select-none" aria-label="答题卡">
    <div className="flex items-baseline justify-between gap-2">
      <h2 className="font-semibold">答题卡</h2>
      {summary != null && <span className="text-sm text-muted-foreground tabular-nums">{summary}</span>}
    </div>
    {progress != null && <Progress value={progress} className="h-1.5" />}
    <div className="-mx-1 flex min-h-0 flex-col gap-3 overflow-y-auto px-1">
      {sections.map((s, si) => (
        <section key={s.id} className="flex flex-col gap-2">
          <h3 className="flex items-baseline gap-1.5 text-xs">
            {onSection ? (
              <button type="button" className={cn('min-w-0 truncate text-left hover:text-foreground', s.current ? 'font-medium text-foreground' : 'text-muted-foreground')} onClick={() => onSection(si)}>
                {s.title}
              </button>
            ) : (
              <span className="min-w-0 truncate text-muted-foreground">{s.title}</span>
            )}
            {s.note && <span className="shrink-0 text-muted-foreground tabular-nums">· {s.note}</span>}
          </h3>
          <div className="grid grid-cols-5 gap-1.5">
            {s.items.map((it) => (
              <button
                key={it.id}
                type="button"
                onClick={() => onJump(si, it.id)}
                className={cn('h-8 rounded-md border text-sm tabular-nums transition-colors hover:border-primary', CELL[it.state])}
                aria-label={`第 ${it.n} 题${STATE_LABEL[it.state]}`}
              >
                {it.n}
              </button>
            ))}
          </div>
        </section>
      ))}
    </div>
    {footer}
  </aside>
);
