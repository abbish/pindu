import React, { useState } from 'react';
import { Check, ChevronRight, MoreHorizontal, RotateCw, Sparkles, Trash2 } from 'lucide-react';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { cn } from '@/lib/utils';
import { PROTOTYPE_LABEL, type ExamGroupDetail, type ExamItem, type GroupParams } from '@/types/exam';
import { GROUP_STATUS, TRANSCRIBED_GROUP_STATUS, answerText, itemNumberText, groupScoreText, itemPromptText, optionLetter, selectOptions } from '@/utils/examDisplay';
import type { MaterialTitles } from './useMaterialTitles';

export interface ExamGroupCardProps {
  group: ExamGroupDetail;
  titles: MaterialTitles;
  /** 有规划 / 出题任务在跑：不能重出、不能删 */
  busy: boolean;
  onOpenPassage: (passageId: number, isClip: boolean) => void;
  onOpenBook: (bookId: number) => void;
  /** 照原卷录入的试卷：「出题」换成「重录」 */
  transcribed?: boolean;
  /** 出 / 重出（录入的试卷：重录）这一组 */
  onGenerate: () => void;
  onDelete: () => void;
}

/** 题组用的材料：短文可点进去；待写的新文章；词汇本 */
const MaterialLine: React.FC<Pick<ExamGroupCardProps, 'group' | 'titles' | 'transcribed' | 'onOpenPassage' | 'onOpenBook'>> = ({ group, titles, transcribed, onOpenPassage, onOpenBook }) => {
  const m = group.material;
  if (m.source === 'none') return null;
  // 录入的试卷里听力还没录到原文
  if (m.source === 'new_passage' && transcribed) return <span>材料：缺听力原文</span>;
  if (m.source === 'new_passage') {
    return (
      <span className="truncate" title={m.brief}>
        材料：待写的新文章
      </span>
    );
  }
  if (m.source === 'passage') {
    const p = titles.passages[m.passageId];
    if (p === null) return <span>材料：素材已删除</span>;
    return (
      <span className="min-w-0 truncate">
        {p?.isClip ? '场景片段：' : '短文：'}
        <button type="button" className="font-medium text-foreground hover:underline" onClick={() => onOpenPassage(m.passageId, p?.isClip ?? false)}>
          {p?.title ?? '…'}
        </button>
      </span>
    );
  }
  const title = titles.books[m.bookId];
  return (
    <span className="min-w-0 truncate">
      词汇本：
      {title === null ? (
        '已删除'
      ) : (
        <button type="button" className="font-medium text-foreground hover:underline" onClick={() => onOpenBook(m.bookId)}>
          {title ?? '…'}
        </button>
      )}
    </span>
  );
};

/** 一道题（只读）：题面、选项或答案、范文、解析 */
const ItemView: React.FC<{ index: number; item: ExamItem; params: GroupParams }> = ({ index, item, params }) => {
  const options = selectOptions(params, item);
  const correct = item.answer.prototype === 'select' ? item.answer.correct : [];
  const answer = item.answer.prototype === 'select' ? '' : answerText(params, item);
  return (
    <li className="space-y-1.5 select-text">
      <div className="text-sm whitespace-pre-wrap">
        <span className="mr-1 text-muted-foreground tabular-nums">{itemNumberText(item.source.label, index)}</span>
        {itemPromptText(item)}
      </div>
      {options.length > 0 && (
        <ul className="grid grid-cols-2 gap-x-6 gap-y-1 pl-5 text-sm">
          {options.map((o, i) => (
            <li key={i} className={cn('flex items-start gap-1.5', correct.includes(i) ? 'font-medium text-success' : 'text-muted-foreground')}>
              <span className="tabular-nums">{optionLetter(i)}.</span>
              <span className="min-w-0">{o}</span>
              {correct.includes(i) && <Check className="mt-0.5 size-3.5 shrink-0" aria-label="正确答案" />}
            </li>
          ))}
        </ul>
      )}
      {answer && (
        <div className="pl-5 text-sm">
          <span className="text-muted-foreground">答案：</span>
          <span className="font-medium text-success">{answer}</span>
        </div>
      )}
      {item.content.prototype === 'write' && item.content.reference && (
        <div className="ml-5 rounded-md bg-muted/50 px-3 py-2 text-sm whitespace-pre-wrap">
          <div className="mb-1 text-xs text-muted-foreground">范文</div>
          {item.content.reference}
        </div>
      )}
      {item.explanation && (
        <div className="pl-5 text-xs text-muted-foreground whitespace-pre-wrap">解析：{item.explanation}</div>
      )}
    </li>
  );
};

/** 题组共用的内容：填空的版式、选词池、匹配的选项 */
const SharedContent: React.FC<{ params: GroupParams }> = ({ params }) => {
  if (params.prototype === 'fill') {
    return (
      <>
        {params.layout && <div className="rounded-md bg-muted/50 px-3 py-2 text-sm whitespace-pre-wrap select-text">{params.layout}</div>}
        {params.bank.length > 0 && <div className="text-sm text-muted-foreground select-text">选词：{params.bank.join(' · ')}</div>}
      </>
    );
  }
  if (params.prototype === 'match' && params.bank.length > 0) {
    return (
      <ul className="space-y-0.5 rounded-md bg-muted/50 px-3 py-2 text-sm select-text">
        {params.bank.map((o) => (
          <li key={o.key}>
            <span className="mr-1 text-muted-foreground">{o.key}.</span>
            {o.text}
          </li>
        ))}
      </ul>
    );
  }
  return null;
};

/**
 * 试卷结构里的一组题：题型名称、原型、分值、材料、出题状态；展开看题目与答案（只读）。
 * 出题失败时原因与「重出这一组」直接显示；其余操作在 ⋯ 里。
 */
export const ExamGroupCard: React.FC<ExamGroupCardProps> = ({ group, titles, busy, transcribed, onOpenPassage, onOpenBook, onGenerate, onDelete }) => {
  const redo = transcribed ? '重录这一组' : '重出这一组';
  const [open, setOpen] = useState(false);
  const status = (transcribed ? TRANSCRIBED_GROUP_STATUS : GROUP_STATUS)[group.status];
  const failed = group.status === 'failed';
  const hasItems = group.items.length > 0;

  return (
    <div className="rounded-lg border">
      <div className="flex items-center gap-3 px-3 py-2.5">
        <Button variant="ghost" size="icon" className="size-7" onClick={() => setOpen((o) => !o)} disabled={!hasItems} aria-label={open ? '收起题目' : '展开题目'} aria-expanded={open}>
          <ChevronRight className={cn('transition-transform', open && 'rotate-90')} />
        </Button>
        <div className="min-w-0 flex-1 space-y-0.5">
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-sm font-medium">{group.typeName}</span>
            <Badge variant="secondary" className="font-normal">
              {PROTOTYPE_LABEL[group.params.prototype]}
            </Badge>
            <span className="text-xs text-muted-foreground tabular-nums">{groupScoreText(group)}</span>
            {group.plays !== null && <span className="text-xs text-muted-foreground">最多播放 {group.plays} 遍</span>}
          </div>
          <div className="flex min-w-0 text-xs text-muted-foreground">
            <MaterialLine group={group} titles={titles} transcribed={transcribed} onOpenPassage={onOpenPassage} onOpenBook={onOpenBook} />
          </div>
          {failed && group.error && <p className="text-xs text-destructive">{group.error}</p>}
        </div>
        <Badge variant="outline" className={cn('shrink-0 border-transparent font-normal', status.className)}>
          {status.label}
        </Badge>
        {failed && (
          <Button size="sm" variant="outline" onClick={onGenerate} disabled={busy}>
            <RotateCw />
            {redo}
          </Button>
        )}
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button variant="ghost" size="icon" className="size-8" aria-label="这一组的更多操作">
              <MoreHorizontal />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            {!failed && (
              <>
                <DropdownMenuItem onSelect={onGenerate} disabled={busy}>
                  {group.status === 'ready' ? <RotateCw /> : <Sparkles />}
                  {group.status === 'ready' ? redo : transcribed ? '录这一组' : '出这一组'}
                </DropdownMenuItem>
                <DropdownMenuSeparator />
              </>
            )}
            <DropdownMenuItem variant="destructive" onSelect={onDelete} disabled={busy}>
              <Trash2 />
              删除这一组…
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
      {open && hasItems && (
        <div className="space-y-3 border-t px-4 py-3 pl-13">
          {group.instructions && <p className="text-sm text-muted-foreground select-text">{group.instructions}</p>}
          <SharedContent params={group.params} />
          <ol className="space-y-3">
            {group.items.map((item, i) => (
              <ItemView key={item.id} index={i} item={item} params={group.params} />
            ))}
          </ol>
        </div>
      )}
    </div>
  );
};
