import React from 'react';
import { Check, X } from 'lucide-react';
import { cn } from '@/lib/utils';
import { letter } from './paper';

export interface ChoiceListProps {
  options: string[];
  /** 选了哪几个（下标） */
  chosen: number[];
  multi: boolean;
  /** 回看：正确答案（下标）；给了就锁住并标出对错 */
  correct?: number[] | null;
  disabled?: boolean;
  /** 共用的短选项（True / False / Not Given）排成一行 */
  inline?: boolean;
  onToggle?: (index: number) => void;
}

/**
 * 选择题的选项（单选 / 多选）：「A. 选项」，选中描边；回看时正确项淡绿、选错的淡红，各带勾叉。
 * 样式与短文练习的 OptionList 一致，多了多选与横排。
 */
export const ChoiceList: React.FC<ChoiceListProps> = ({ options, chosen, multi, correct, disabled, inline, onToggle }) => {
  const review = correct != null;
  return (
    <div className={cn('flex gap-1.5', inline ? 'flex-wrap' : 'flex-col')} role={multi ? 'group' : 'radiogroup'} aria-label="选项">
      {options.map((option, i) => {
        const picked = chosen.includes(i);
        const isAnswer = review && correct.includes(i);
        const wrongPick = review && picked && !isAnswer;
        return (
          <button
            key={i}
            type="button"
            role={multi ? 'checkbox' : 'radio'}
            aria-checked={picked}
            disabled={disabled || review}
            onClick={() => onToggle?.(i)}
            className={cn(
              'flex items-center gap-2.5 rounded-md border px-3 py-2 text-left transition-colors disabled:cursor-default',
              !review && !disabled && 'hover:bg-muted/60',
              !review && picked && 'border-primary bg-accent/50',
              !review && disabled && 'opacity-70',
              isAnswer && 'border-success/40 bg-success-soft',
              wrongPick && 'border-destructive/40 bg-destructive/10',
              review && picked && isAnswer && 'ring-1 ring-success/40',
            )}
          >
            {multi && (
              <span className={cn('flex size-4 shrink-0 items-center justify-center rounded-sm border', picked && 'border-primary bg-primary text-primary-foreground')} aria-hidden>
                {picked && <Check className="size-3" />}
              </span>
            )}
            <span className="text-muted-foreground tabular-nums">{letter(i)}.</span>
            <span className="min-w-0 flex-1">{option}</span>
            {isAnswer && <Check className="size-4 shrink-0 text-success" />}
            {wrongPick && <X className="size-4 shrink-0 text-destructive" />}
          </button>
        );
      })}
    </div>
  );
};
