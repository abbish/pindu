import React from 'react';
import { Check, X } from 'lucide-react';
import { cn } from '@/lib/utils';

const letter = (i: number) => String.fromCharCode(65 + i);

export interface OptionListProps {
  options: string[];
  /** 选了哪个（下标字符串）；还没选为空 */
  value: string;
  /** 正确答案（下标字符串），锁定后用来标对错 */
  answer?: string | null;
  /** 交卷 / 选定后锁住：正确项淡绿、选错的淡红，各带勾叉 */
  locked: boolean;
  onChoose?: (value: string) => void;
  className?: string;
}

/**
 * 四选一的选项（阅读、听力的选择题与词汇理解共用）：「A. 选项」一行一个，选中时描边；锁住后正确项淡绿、选错的淡红。
 */
export const OptionList: React.FC<OptionListProps> = ({ options, value, answer, locked, onChoose, className }) => (
  <div className={cn('flex flex-col gap-1.5', className)} role="radiogroup" aria-label="选项">
    {options.map((option, i) => {
      const v = String(i);
      const picked = value === v;
      const isAnswer = locked && v === answer;
      const wrongPick = locked && picked && v !== answer;
      return (
        <button
          key={i}
          type="button"
          role="radio"
          aria-checked={picked}
          disabled={locked}
          onClick={() => onChoose?.(v)}
          className={cn(
            'flex items-center gap-2.5 rounded-md border px-3 py-2 text-left transition-colors',
            !locked && 'hover:bg-muted/60',
            !locked && picked && 'border-primary bg-accent/50',
            isAnswer && 'border-success/40 bg-success-soft',
            wrongPick && 'border-destructive/40 bg-destructive/10'
          )}
        >
          <span className="text-muted-foreground tabular-nums">{letter(i)}.</span>
          <span className="min-w-0 flex-1">{option}</span>
          {isAnswer && <Check className="size-4 shrink-0 text-success" />}
          {wrongPick && <X className="size-4 shrink-0 text-destructive" />}
        </button>
      );
    })}
  </div>
);
