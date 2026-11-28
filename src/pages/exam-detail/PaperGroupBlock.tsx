import React from 'react';
import { Check, CircleAlert, FileImage, Lightbulb, MoreHorizontal, Pencil, RotateCw, Settings2, Trash2 } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';
import { cn } from '@/lib/utils';
import type { ExamGroupDetail, ExamItem, GroupParams } from '@/types/exam';
import { GROUP_STATUS, TRANSCRIBED_GROUP_STATUS, answerText, groupHeading, needsCheck, noteText, wordLimitStated } from '@/utils/examDisplay';
import { ExamFigure, ExamFigures } from '../exam-practice/ExamFigure';
import { ExamMarkdown } from '../exam-practice/ExamMarkdown';
import { ItemNumber, MatchBank } from '../exam-practice/ItemViews';
import { itemsByBlank, selectOptions, splitBlanks, wordLimitText } from '../exam-practice/paper';

export interface PaperGroupBlockProps {
  group: ExamGroupDetail;
  /** 所在部分的标题：题组名称和它一样时不再显示 */
  sectionTitle?: string;
  numbers: Map<number, string>;
  /** 标出正确答案与解析 */
  showAnswers: boolean;
  /** 照原卷录入的试卷：「出题」说成「录入」，显示核对提示 */
  transcribed: boolean;
  /** 有后台任务在改这份试卷：不能改、不能重做 */
  busy: boolean;
  onEditItem: (item: ExamItem) => void;
  onConfirmItem: (item: ExamItem) => void;
  onEditGroup: () => void;
  onRedo: () => void;
  onDelete: () => void;
  /** 照原卷录入：看这组在原卷上的那一页 */
  onShowSource?: (page: number) => void;
}

/** 空位：没显示答案时是横线，显示答案时是答案；版式里的空位点一下改这道题 */
const Blank: React.FC<{ n: string | undefined; answer: string; show: boolean; onEdit?: () => void }> = ({ n, answer, show, onEdit }) => {
  const body = (
    <>
      {n != null && <ItemNumber n={n} className="h-5 min-w-5 self-center text-[11px]" />}
      {show && answer ? <span className="rounded bg-success-soft px-1.5 font-medium text-success">{answer}</span> : <span className="inline-block w-20 border-b border-foreground/50">&nbsp;</span>}
    </>
  );
  if (!onEdit) return <span className="inline-flex items-baseline gap-1 align-baseline">{body}</span>;
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button type="button" className="inline-flex items-baseline gap-1 rounded align-baseline outline-none hover:bg-accent focus-visible:ring-[3px] focus-visible:ring-ring/50" aria-label={`修改第 ${n ?? ''} 题`} onClick={onEdit}>
          {body}
        </button>
      </TooltipTrigger>
      <TooltipContent>修改</TooltipContent>
    </Tooltip>
  );
};

/** 解析（显示答案时） */
const Explanation: React.FC<{ text: string | null | undefined }> = ({ text }) =>
  text ? (
    <p className="flex gap-2 rounded-md bg-muted/50 px-3 py-2 text-sm text-muted-foreground select-text">
      <Lightbulb className="mt-0.5 size-4 shrink-0" />
      <span className="min-w-0 flex-1 whitespace-pre-line">{text}</span>
    </p>
  ) : null;

/** 照原卷录入时拿不准的地方：一行说明，没问题就点掉，不对用右边的「修改」 */
const CheckNote: React.FC<{ doubt: string; busy: boolean; onConfirm: () => void }> = ({ doubt, busy, onConfirm }) => (
  <p className="flex items-center gap-2 text-sm text-warning">
    <CircleAlert className="size-4 shrink-0" />
    <span className="min-w-0 select-text">{doubt}</span>
    <Button size="sm" variant="ghost" className="h-6 px-2 text-muted-foreground" onClick={onConfirm} disabled={busy}>
      没问题
    </Button>
  </p>
);

/** 选项都不长时排成一行（像卷面），有长的一行一个 */
const SHORT_OPTION = 28;

/** 卷面上的选项：「A. leather」；显示答案时正确项标绿 */
const OptionsLine: React.FC<{ options: string[]; correct: number[]; show: boolean }> = ({ options, correct, show }) => {
  const short = options.every((o) => o.length <= SHORT_OPTION);
  return (
    <div className={cn('text-[15px]', short ? 'flex flex-wrap gap-x-10 gap-y-1' : 'flex flex-col gap-1')}>
      {options.map((o, i) => {
        const right = show && correct.includes(i);
        return (
          <span key={i} className={cn('inline-flex items-baseline gap-1.5 rounded px-1 select-text', right && 'bg-success-soft font-medium text-success')}>
            <span className={cn('tabular-nums', !right && 'text-muted-foreground')}>{String.fromCharCode(65 + i)}.</span>
            <span>{o}</span>
            {right && <Check className="size-3.5 shrink-0 self-center" aria-label="正确答案" />}
          </span>
        );
      })}
    </div>
  );
};

/** 一道题的卷面内容（不含题号） */
const ItemBody: React.FC<{ item: ExamItem; params: GroupParams; showAnswers: boolean; instructions: string }> = ({ item, params, showAnswers, instructions }) => {
  const figure = item.source.figure && <ExamFigure figure={item.source.figure} />;
  const c = item.content;
  const a = item.answer;
  switch (c.prototype) {
    case 'select': {
      const correct = a.prototype === 'select' ? a.correct : [];
      return (
        <>
          <p className="select-text">{c.stem}</p>
          {figure}
          <OptionsLine options={selectOptions(params, c)} correct={correct} show={showAnswers} />
        </>
      );
    }
    case 'match':
      return (
        <>
        {figure}
        <p className="flex flex-wrap items-baseline gap-2 select-text">
          <span>{c.prompt}</span>
          {showAnswers && a.prototype === 'match' ? <span className="rounded bg-success-soft px-1.5 font-medium text-success">{a.key}</span> : <span className="inline-block w-10 border-b border-foreground/50">&nbsp;</span>}
        </p>
        </>
      );
    case 'fill':
      return c.text ? (
        <>
        {figure}
        <p className="leading-loose select-text">
          {splitBlanks(c.text).map((part, j) =>
            part.kind === 'text' ? <React.Fragment key={j}>{part.text}</React.Fragment> : <Blank key={j} n={undefined} answer={answerText(params, item)} show={showAnswers} />
          )}
        </p>
        </>
      ) : (
        <>
          {figure}
          <Blank n={undefined} answer={answerText(params, item)} show={showAnswers} />
        </>
      );
    case 'order':
      return (
        <>
          {figure}
          <ol className="flex flex-col gap-1 text-sm">
            {c.segments.map((s, i) => (
              <li key={i} className="flex gap-2 select-text">
                <span className="w-5 shrink-0 text-muted-foreground tabular-nums">{String.fromCharCode(65 + i)}.</span>
                <span className="min-w-0 flex-1">{s}</span>
              </li>
            ))}
          </ol>
          {showAnswers && <p className="text-sm text-success select-text">{answerText(params, item)}</p>}
        </>
      );
    case 'write':
      return (
        <>
          {figure}
          <ExamMarkdown text={c.prompt} />
          {params.prototype === 'write' && wordLimitText(params.minWords, params.maxWords) && !wordLimitStated(instructions, params.minWords, params.maxWords) && <p className="text-sm text-muted-foreground">{wordLimitText(params.minWords, params.maxWords)}</p>}
          {showAnswers && c.reference && (
            <details className="rounded-lg border px-4 py-2 text-sm">
              <summary className="cursor-default py-1 text-muted-foreground select-none">参考范文</summary>
              <ExamMarkdown text={c.reference} className="pt-2 pb-1" />
            </details>
          )}
        </>
      );
    case 'speak':
      return (
        <>
          {figure}
          <ExamMarkdown text={c.prompt} />
          {c.text && <p className="rounded-lg border bg-card px-4 py-3 select-text">{c.text}</p>}
        </>
      );
  }
};

/**
 * 试卷详情卷面上的一组题：题型名称与题号范围、作答说明、插图、题目（与考试页同样的排法）；
 * 显示答案时标出正确答案与解析。照原卷录入时拿不准的题显示一行说明。
 * 还没出好 / 录好的组只显示状态与重做；其余操作在悬停出现的 ⋯ 里，每道题悬停出现「修改」。
 */
export const PaperGroupBlock: React.FC<PaperGroupBlockProps> = ({ group, sectionTitle = '', numbers, showAnswers, transcribed, busy, onEditItem, onConfirmItem, onEditGroup, onRedo, onDelete, onShowSource }) => {
  const params = group.params;
  const status = (transcribed ? TRANSCRIBED_GROUP_STATUS : GROUP_STATUS)[group.status];
  const first = numbers.get(group.items[0]?.id ?? -1);
  const last = numbers.get(group.items[group.items.length - 1]?.id ?? -1);
  const redoLabel = transcribed ? '重新录入' : group.status === 'pending' ? '出题' : '重新出题';
  const byBlank = itemsByBlank(group.items);

  const items =
    params.prototype === 'fill' && params.layout ? (
      <div className="rounded-lg border bg-card px-5 py-4 leading-loose">
        <ExamMarkdown
          text={params.layout}
          renderBlank={(n) => {
            const item = byBlank.get(n);
            return item ? <Blank n={numbers.get(item.id)} answer={answerText(params, item)} show={showAnswers} onEdit={busy ? undefined : () => onEditItem(item)} /> : <span>____</span>;
          }}
        />
      </div>
    ) : null;

  return (
    <section className="group/block flex flex-col gap-4">
      <header className="flex items-start gap-2">
        <div className="min-w-0 flex-1 space-y-1">
          <h3 className="flex flex-wrap items-baseline gap-x-2 font-semibold select-none">
            {groupHeading(sectionTitle, group.typeName)}
            {first != null && (
              <span className="text-sm font-normal text-muted-foreground tabular-nums">
                {first === last ? `第 ${first} 题` : `第 ${first}–${last} 题`} · 每题 {group.points} 分
              </span>
            )}
          </h3>
          {noteText(group.instructions) && <ExamMarkdown text={noteText(group.instructions)} className="text-sm text-muted-foreground" />}
        </div>
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button variant="ghost" size="icon" className="size-8 opacity-0 group-hover/block:opacity-100 focus-visible:opacity-100 data-[state=open]:opacity-100" aria-label="这一组的更多操作">
              <MoreHorizontal />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            <DropdownMenuItem onSelect={onEditGroup} disabled={busy}>
              <Settings2 />
              编辑题组…
            </DropdownMenuItem>
            {group.status === 'ready' && (
              <DropdownMenuItem onSelect={onRedo} disabled={busy}>
                <RotateCw />
                {transcribed ? '重新录入…' : '重新出题'}
              </DropdownMenuItem>
            )}
            {onShowSource && group.pages.length > 0 && (
              <DropdownMenuItem onSelect={() => onShowSource(group.pages[0])}>
                <FileImage />
                查看原卷第 {group.pages.join('、')} 页
              </DropdownMenuItem>
            )}
            <DropdownMenuSeparator />
            <DropdownMenuItem variant="destructive" onSelect={onDelete} disabled={busy}>
              <Trash2 />
              删除这一组…
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </header>

      {group.status !== 'ready' && (
        <div className={cn('flex flex-wrap items-center gap-3 text-sm', group.status === 'failed' ? 'text-destructive' : 'text-muted-foreground')}>
          <span className="min-w-0 flex-1">{group.status === 'failed' && group.error ? `${status.label}：${group.error}` : status.label}</span>
          <Button size="sm" variant="outline" className="text-foreground" onClick={onRedo} disabled={busy}>
            <RotateCw />
            {redoLabel}
          </Button>
        </div>
      )}

      <ExamFigures figures={group.figures} />
      {params.prototype === 'match' && params.bank.length > 0 && <MatchBank bank={params.bank} />}
      {params.prototype === 'fill' && params.bank.length > 0 && (
        <div className="flex flex-wrap gap-x-4 gap-y-1 rounded-lg border bg-muted/40 px-4 py-2.5 text-sm select-text">
          {params.bank.map((w) => (
            <span key={w}>{w}</span>
          ))}
        </div>
      )}
      {items}

      <div className="flex flex-col gap-5">
        {group.items.map((item) => {
          const layoutBlank = params.prototype === 'fill' && params.layout;
          const check = transcribed && needsCheck(item);
          // 版式里的空位已经显示过；这里只剩核对提示与解析
          if (layoutBlank && !check && !(showAnswers && item.explanation)) return null;
          return (
            <div key={item.id} className="group/item flex items-start gap-3">
              <ItemNumber n={numbers.get(item.id)} className="mt-0.5" />
              <div className="flex min-w-0 flex-1 flex-col gap-2">
                {layoutBlank && item.source.figure && <ExamFigure figure={item.source.figure} />}
                {!layoutBlank && <ItemBody item={item} params={params} showAnswers={showAnswers} instructions={noteText(group.instructions)} />}
                {check && item.source.doubt && <CheckNote doubt={item.source.doubt} busy={busy} onConfirm={() => onConfirmItem(item)} />}
                {showAnswers && <Explanation text={item.explanation} />}
              </div>
              <Tooltip>
                <TooltipTrigger asChild>
                  <Button variant="ghost" size="icon-sm" className="opacity-0 group-hover/item:opacity-100 focus-visible:opacity-100" aria-label={`修改第 ${numbers.get(item.id) ?? ''} 题`} onClick={() => onEditItem(item)} disabled={busy}>
                    <Pencil />
                  </Button>
                </TooltipTrigger>
                <TooltipContent>修改</TooltipContent>
              </Tooltip>
            </div>
          );
        })}
      </div>
    </section>
  );
};
