import React, { useState } from 'react';
import { ArrowDown, ArrowUp, Check } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Textarea } from '@/components/ui/textarea';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { cn } from '@/lib/utils';
import type { BankOption, GroupParams, ItemResponse, PaperGroup, PaperItem } from '@/types/exam';
import { ChoiceList } from './ChoiceList';
import { ExamMarkdown } from './ExamMarkdown';
import { ExamFigure } from './ExamFigure';
import {
  countWords,
  currentOrder,
  isAnswered,
  itemsByBlank,
  moveIndex,
  orderedSegments,
  selectOptions,
  splitBlanks,
  toggleChoice,
  wordLimitState,
  wordLimitText,
} from './paper';

/** 小题的 DOM id（答题卡点题号跳过去） */
export const itemDomId = (itemId: number) => `exam-item-${itemId}`;

/** 一组题共用的作答接口 */
export interface GroupAnswerProps {
  group: PaperGroup;
  /** 小题 id → 题号 */
  numbers: Map<number, string>;
  responses: Record<number, ItemResponse | undefined>;
  onChange: (itemId: number, response: ItemResponse | null) => void;
  /** 这一部分时间到了：只能看 */
  disabled: boolean;
}

/** 题号 */
export const ItemNumber: React.FC<{ n: string | undefined; answered?: boolean; className?: string }> = ({ n, answered, className }) => (
  <span
    className={cn(
      'inline-flex h-6 min-w-6 shrink-0 items-center justify-center rounded-md border px-1.5 text-xs font-medium tabular-nums select-none',
      answered ? 'border-primary bg-primary text-primary-foreground' : 'bg-background text-muted-foreground',
      className,
    )}
  >
    {n ?? '·'}
  </span>
);

/** 一道小题的外框：题号 + 内容 */
/** figureInside：插图由题目自己放（选择题放在题干和选项之间，像卷面） */
const ItemRow: React.FC<{ item: PaperItem; n: string | undefined; answered: boolean; figureInside?: boolean; children: React.ReactNode }> = ({ item, n, answered, figureInside, children }) => (
  <div id={itemDomId(item.id)} className="flex scroll-mt-24 items-start gap-3">
    <ItemNumber n={n} answered={answered} className="mt-0.5" />
    <div className="flex min-w-0 flex-1 flex-col gap-2">
      {item.figure && !figureInside && <ExamFigure figure={item.figure} />}
      {children}
    </div>
  </div>
);

// ==================== 选择 ====================

export const SelectGroupView: React.FC<GroupAnswerProps> = ({ group, numbers, responses, onChange, disabled }) => {
  const params = group.params;
  if (params.prototype !== 'select') return null;
  const shared = params.options.length > 0;
  return (
    <div className="flex flex-col gap-5">
      {group.items.map((item) => {
        if (item.content.prototype !== 'select') return null;
        const r = responses[item.id];
        const chosen = r?.prototype === 'select' ? r.chosen : [];
        return (
          <ItemRow key={item.id} item={item} n={numbers.get(item.id)} answered={chosen.length > 0} figureInside>
            <p className="select-text">{item.content.stem}</p>
            {item.figure && <ExamFigure figure={item.figure} />}
            <ChoiceList
              options={selectOptions(params, item.content)}
              chosen={chosen}
              multi={params.multi}
              inline={shared}
              disabled={disabled}
              onToggle={(i) => {
                const next = toggleChoice(chosen, i, params.multi);
                onChange(item.id, next.length > 0 ? { prototype: 'select', chosen: next } : null);
              }}
            />
          </ItemRow>
        );
      })}
    </div>
  );
};

// ==================== 匹配 ====================

/** 匹配题的选项池（组顶部显示一次） */
export const MatchBank: React.FC<{ bank: BankOption[] }> = ({ bank }) => (
  <ul className="flex flex-col gap-1 rounded-lg border bg-muted/40 px-4 py-3 text-sm select-text">
    {bank.map((b) => (
      <li key={b.key} className="flex gap-2">
        <span className="w-6 shrink-0 font-medium tabular-nums">{b.key}</span>
        <span className="min-w-0 flex-1">{b.text}</span>
      </li>
    ))}
  </ul>
);

/** 选项不多时每个条目一排编号按钮，多了用下拉 */
const MATCH_BUTTONS_MAX = 8;

export const MatchGroupView: React.FC<GroupAnswerProps> = ({ group, numbers, responses, onChange, disabled }) => {
  const params = group.params;
  if (params.prototype !== 'match') return null;
  const keyOf = (id: number) => {
    const r = responses[id];
    return r?.prototype === 'match' ? r.key : '';
  };
  /** 不能重复用时，别的条目已经选过的选项 */
  const usedElsewhere = (itemId: number) => (params.reuse ? new Set<string>() : new Set(group.items.filter((i) => i.id !== itemId).map((i) => keyOf(i.id)).filter(Boolean)));
  const choose = (itemId: number, key: string) => onChange(itemId, key === keyOf(itemId) ? null : { prototype: 'match', key });
  return (
    <div className="flex flex-col gap-4">
      <MatchBank bank={params.bank} />
      {group.items.map((item) => {
        if (item.content.prototype !== 'match') return null;
        const key = keyOf(item.id);
        const used = usedElsewhere(item.id);
        return (
          <ItemRow key={item.id} item={item} n={numbers.get(item.id)} answered={key !== ''}>
            <p className="select-text">{item.content.prompt}</p>
            {params.bank.length <= MATCH_BUTTONS_MAX ? (
              <div className="flex flex-wrap gap-1.5" role="radiogroup" aria-label="选项">
                {params.bank.map((b) => (
                  <Button
                    key={b.key}
                    type="button"
                    size="sm"
                    variant={key === b.key ? 'default' : 'outline'}
                    role="radio"
                    aria-checked={key === b.key}
                    title={used.has(b.key) ? `${b.text}（别的题已经选了）` : b.text}
                    className={cn('min-w-9 tabular-nums', used.has(b.key) && key !== b.key && 'text-muted-foreground')}
                    disabled={disabled}
                    onClick={() => choose(item.id, b.key)}
                  >
                    {b.key}
                  </Button>
                ))}
              </div>
            ) : (
              <Select value={key || undefined} onValueChange={(v) => choose(item.id, v)} disabled={disabled}>
                <SelectTrigger className="w-full max-w-md">
                  <SelectValue placeholder="选一个" />
                </SelectTrigger>
                <SelectContent>
                  {params.bank.map((b) => (
                    <SelectItem key={b.key} value={b.key}>
                      <span className="font-medium tabular-nums">{b.key}</span>
                      <span className={cn('truncate', used.has(b.key) && 'text-muted-foreground')}>{b.text}</span>
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            )}
          </ItemRow>
        );
      })}
    </div>
  );
};

// ==================== 填空 ====================

/** 选词池：点一个词填进当前的空 */
const WordBank: React.FC<{ words: string[]; used: Set<string>; disabled: boolean; onPick: (word: string) => void }> = ({ words, used, disabled, onPick }) => (
  <div className="flex flex-wrap gap-1.5 rounded-lg border bg-muted/40 px-3 py-2.5" aria-label="选词">
    {words.map((w) => (
      <Button
        key={w}
        type="button"
        size="sm"
        variant="outline"
        className={cn('h-7 bg-background', used.has(w.toLowerCase()) && 'text-muted-foreground line-through decoration-muted-foreground/60')}
        disabled={disabled}
        onClick={() => onPick(w)}
      >
        {w}
      </Button>
    ))}
  </div>
);

export const FillGroupView: React.FC<GroupAnswerProps> = ({ group, numbers, responses, onChange, disabled }) => {
  const params = group.params;
  const [active, setActive] = useState<number | null>(null);
  if (params.prototype !== 'fill') return null;
  const byBlank = itemsByBlank(group.items);
  const textOf = (id: number) => {
    const r = responses[id];
    return r?.prototype === 'fill' ? r.text : '';
  };
  const setText = (id: number, text: string) => onChange(id, text.trim() ? { prototype: 'fill', text } : null);
  const used = new Set(group.items.map((i) => textOf(i.id).trim().toLowerCase()).filter(Boolean));
  /** 当前的空：点过的那个，没点过时是第一个没填的 */
  const current = active ?? group.items.find((i) => !textOf(i.id).trim())?.id ?? group.items[0]?.id ?? null;
  const pick = (word: string) => {
    if (current == null) return;
    setText(current, word);
    const order = group.items.map((i) => i.id);
    const from = order.indexOf(current);
    const next = [...order.slice(from + 1), ...order.slice(0, from)].find((id) => !textOf(id).trim());
    setActive(next ?? current);
    if (next != null) document.getElementById(`${itemDomId(next)}-input`)?.focus({ preventScroll: true });
  };
  const blank = (n: number) => {
    const item = byBlank.get(n);
    if (!item) return <span className="text-muted-foreground">____</span>;
    const value = textOf(item.id);
    return (
      <span id={itemDomId(item.id)} className="inline-flex scroll-mt-24 items-center gap-1 align-middle">
        <ItemNumber n={numbers.get(item.id)} answered={value.trim() !== ''} className="h-5 min-w-5 text-[11px]" />
        <Input
          id={`${itemDomId(item.id)}-input`}
          value={value}
          disabled={disabled}
          onFocus={() => setActive(item.id)}
          onChange={(e) => setText(item.id, e.target.value)}
          className={cn('inline-flex h-7 w-40 px-2 py-0 text-sm', current === item.id && params.bank.length > 0 && !disabled && 'border-primary')}
          aria-label={`第 ${numbers.get(item.id) ?? ''} 空`}
          autoComplete="off"
          spellCheck={false}
        />
      </span>
    );
  };
  return (
    <div className="flex flex-col gap-4">
      {params.maxWords != null && <p className="text-sm text-muted-foreground">每空最多 {params.maxWords} 个词</p>}
      {params.bank.length > 0 && <WordBank words={params.bank} used={used} disabled={disabled} onPick={pick} />}
      {params.layout ? (
        <div className="rounded-lg border bg-card px-5 py-4 leading-loose">
          <ExamMarkdown text={params.layout} renderBlank={blank} />
        </div>
      ) : (
        <div className="flex flex-col gap-3">
          {group.items.map((item) => {
            if (item.content.prototype !== 'fill') return null;
            const text = item.content.text ?? `[[${item.content.blank}]]`;
            const parts = splitBlanks(text);
            return (
              <div key={item.id} className="flex flex-col gap-2">
                {item.figure && <ExamFigure figure={item.figure} />}
                <p className="leading-loose select-text">
                  {parts.map((part, j) => (part.kind === 'text' ? <React.Fragment key={j}>{part.text}</React.Fragment> : <React.Fragment key={j}>{blank(part.n)}</React.Fragment>))}
                </p>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
};

// ==================== 排序 ====================

export const OrderGroupView: React.FC<GroupAnswerProps> = ({ group, numbers, responses, onChange, disabled }) => (
  <div className="flex flex-col gap-5">
    {group.items.map((item) => {
      if (item.content.prototype !== 'order') return null;
      const segments = item.content.segments;
      const r = responses[item.id];
      const answered = isAnswered(r);
      const order = currentOrder(r, segments.length);
      const move = (from: number, to: number) => onChange(item.id, { prototype: 'order', order: moveIndex(order, from, to) });
      return (
        <ItemRow key={item.id} item={item} n={numbers.get(item.id)} answered={answered}>
          <ol className="flex flex-col gap-1.5">
            {orderedSegments(segments, order).map((seg, pos) => (
              <li key={order[pos]} className="flex items-center gap-2 rounded-md border bg-card px-3 py-1.5">
                <span className="w-5 shrink-0 text-sm text-muted-foreground tabular-nums">{pos + 1}</span>
                <span className="min-w-0 flex-1 select-text">{seg}</span>
                <Button type="button" variant="ghost" size="icon-sm" aria-label="上移" disabled={disabled || pos === 0} onClick={() => move(pos, pos - 1)}>
                  <ArrowUp />
                </Button>
                <Button type="button" variant="ghost" size="icon-sm" aria-label="下移" disabled={disabled || pos === segments.length - 1} onClick={() => move(pos, pos + 1)}>
                  <ArrowDown />
                </Button>
              </li>
            ))}
          </ol>
          {!answered && !disabled && (
            <Button type="button" variant="outline" size="sm" className="self-start" onClick={() => onChange(item.id, { prototype: 'order', order })}>
              <Check />
              就按这个顺序
            </Button>
          )}
        </ItemRow>
      );
    })}
  </div>
);

// ==================== 书面作答 ====================

export const WriteGroupView: React.FC<GroupAnswerProps> = ({ group, numbers, responses, onChange, disabled }) => {
  const params: GroupParams = group.params;
  if (params.prototype !== 'write') return null;
  const limit = wordLimitText(params.minWords, params.maxWords);
  return (
    <div className="flex flex-col gap-6">
      {group.items.map((item) => {
        if (item.content.prototype !== 'write') return null;
        const r = responses[item.id];
        const text = r?.prototype === 'write' ? r.text : '';
        const count = countWords(text);
        const state = text.trim() ? wordLimitState(count, params.minWords, params.maxWords) : 'ok';
        return (
          <ItemRow key={item.id} item={item} n={numbers.get(item.id)} answered={text.trim() !== ''}>
            <ExamMarkdown text={item.content.prompt} />
            <Textarea
              value={text}
              disabled={disabled}
              onChange={(e) => onChange(item.id, e.target.value.trim() ? { prototype: 'write', text: e.target.value } : null)}
              className="min-h-64 text-base leading-relaxed"
              spellCheck={false}
              aria-label={`第 ${numbers.get(item.id) ?? ''} 题作答`}
            />
            <p className="flex justify-end gap-2 text-sm text-muted-foreground tabular-nums select-none">
              <span className={cn(state !== 'ok' && 'text-warning')}>
                {count} 词{state === 'short' ? '，还不够' : state === 'long' ? '，超了' : ''}
              </span>
              {limit && <span>· 要求 {limit}</span>}
            </p>
          </ItemRow>
        );
      })}
    </div>
  );
};
