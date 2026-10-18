import React, { useMemo, useState } from 'react';
import { ArrowDown, ArrowUp, BookOpen, ChevronDown, Clapperboard, FileText, Loader2, Lock, Plus, Search, Sparkles, X } from 'lucide-react';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { DropdownMenu, DropdownMenuCheckboxItem, DropdownMenuContent, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Skeleton } from '@/components/ui/skeleton';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import { cn } from '@/lib/utils';
import { formatDate } from '@/utils/datetime';
import { LEVEL_LABEL, MODE_LABEL } from '@/utils/passage';
import type { PassageMode, PlanPassageCandidate, PlanPassageInput, PlanPassageStatus, PlanWordBookCandidate, QuestionSetSummary } from '@/types/passage';

/**
 * 计划里一篇短文的编辑态。一篇短文可以排几项练习（D68）：选了的题组按「先理解、后巩固」的顺序
 * （阅读 / 听力在前、词汇理解在后）各占一项，隔一个间隔出现；一套都不选就是只朗读。
 */
export interface PlanPassageDraft {
  passageId: number;
  title: string;
  level: string;
  wordCount: number;
  /** 这篇短文的题组（新到旧） */
  sets: QuestionSetSummary[];
  /** 要做的题组；为空：只朗读，点「读完了」算完成 */
  setIds: number[];
  /** 已完成的练习：题组 id（只朗读完成为 null）。完成的不能去掉，有完成的短文不能移除 */
  doneSetIds: (number | null)[];
  /** 最近一项的完成日期 */
  completedAt?: string | null;
  /** 视频切片：不用题组时是「看视频跟读」 */
  isVideo?: boolean;
  /** 词汇本（D69）：题组挂在它的练习载体上（passageId 是载体，还没出过题时为 0），只有词汇理解、没有只朗读 */
  wordBookId?: number;
  /** false：不能只朗读（新建计划没选「朗读跟读」时）；一套题都没选的不排进计划 */
  readOnly?: boolean;
  /** 还没有题、可以自动出题的方式（D71） */
  generatable?: PassageMode[];
  /** 选了的、等待出题的方式：先排上，建好后自动出题、出好自动挂上 */
  pendingModes?: PassageMode[];
}

/** 这一项能不能只朗读（词汇本不能；没选「朗读跟读」时不能） */
export const canReadOnly = (d: Pick<PlanPassageDraft, 'wordBookId' | 'readOnly'>) => !d.wordBookId && d.readOnly !== false;

/** 列表里的唯一键：词汇本按词汇本编号（载体可能还没建） */
export const draftKey = (d: Pick<PlanPassageDraft, 'wordBookId' | 'passageId'>) => (d.wordBookId ? `b${d.wordBookId}` : `p${d.passageId}`);

/** 每几天一项（后端允许 1–30） */
export const PASSAGE_INTERVAL_OPTIONS = [1, 2, 3, 5, 7];
export const DEFAULT_PASSAGE_INTERVAL = 2;

export const intervalLabel = (days: number) => (days === 1 ? '每天一项' : `每 ${days} 天一项`);
export { MODE_LABEL };

const MODE_ORDER: Record<PassageMode, number> = { reading: 0, listening: 1, vocab: 2 };

/** 一篇短文要做的题组，按练习顺序：阅读 / 听力在前、词汇理解在后，同一种方式早建的在前 */
export const orderedSets = (d: Pick<PlanPassageDraft, 'sets' | 'setIds'>): QuestionSetSummary[] =>
  d.sets
    .map((s, i) => ({ s, i }))
    .filter(({ s }) => d.setIds.includes(s.id))
    .sort((a, b) => MODE_ORDER[a.s.mode] - MODE_ORDER[b.s.mode] || b.i - a.i)
    .map(({ s }) => s);

/** 题组列表按练习顺序排（下拉菜单用） */
const setsInOrder = (sets: QuestionSetSummary[]) =>
  sets
    .map((s, i) => ({ s, i }))
    .sort((a, b) => MODE_ORDER[a.s.mode] - MODE_ORDER[b.s.mode] || b.i - a.i)
    .map(({ s }) => s);

/** 候选 → 编辑态：默认先做一套阅读 / 听力（最早的），有词汇理解再做一套词汇理解；没有题就只朗读 */
export const draftFromCandidate = (c: PlanPassageCandidate): PlanPassageDraft => {
  const earliest = (pick: (s: QuestionSetSummary) => boolean) => [...c.sets].reverse().find(pick);
  const chosen = [earliest((s) => s.mode !== 'vocab'), earliest((s) => s.mode === 'vocab')].filter((s): s is QuestionSetSummary => Boolean(s));
  return {
    passageId: c.passage.id,
    title: c.passage.title,
    level: c.passage.level,
    wordCount: c.passage.wordCount,
    sets: c.sets,
    setIds: chosen.map((s) => s.id),
    doneSetIds: [],
    isVideo: c.passage.origin === 'video',
  };
};

/** 词汇本 → 编辑态（D69）：题组挂在练习载体上，默认用最早的一套词汇理解题 */
export const draftFromWordBook = (b: PlanWordBookCandidate): PlanPassageDraft => {
  const earliest = [...b.sets].reverse().find((s) => s.mode === 'vocab');
  return {
    passageId: b.carrierId ?? 0,
    title: b.title,
    level: '',
    wordCount: b.wordCount,
    sets: b.sets,
    setIds: earliest ? [earliest.id] : [],
    doneSetIds: [],
    wordBookId: b.id,
    readOnly: false,
  };
};

/** 编辑态 → 计划的任务列表：每篇按练习顺序展开成几项（已有的题与等待出题的按阅读 → 听力 → 词汇理解排）；
 * 一套题都没选、又不能只朗读的不排 */
export const toPassageInputs = (items: PlanPassageDraft[]): PlanPassageInput[] =>
  items.flatMap((i): PlanPassageInput[] => {
    const tasks: PlanPassageInput[] = [
      ...orderedSets(i).map((s) => ({ passageId: i.passageId, setId: s.id, mode: s.mode })),
      ...(i.pendingModes ?? []).map((mode) => ({ passageId: i.passageId, setId: null, mode, pending: true })),
    ].sort((a, b) => MODE_ORDER[a.mode ?? 'reading'] - MODE_ORDER[b.mode ?? 'reading']);
    if (tasks.length > 0) return tasks;
    return canReadOnly(i) ? [{ passageId: i.passageId, setId: null, mode: 'reading' as PassageMode }] : [];
  });

/** 每篇短文的练习排在第几天（新建计划时显示，如「第 1、3 天」） */
export const taskDayNotes = (items: PlanPassageDraft[], interval: number, perDay = 1): string[] => {
  let index = 0;
  return items.map((i) => {
    const count = toPassageInputs([i]).length;
    if (count === 0) return '';
    const days = [...new Set(Array.from({ length: count }, (_, k) => Math.floor((index + k) / perDay) * interval + 1))];
    index += count;
    return `第 ${days.join('、')} 天`;
  });
};

/** 「几天学完」（D72）→ 做题与朗读的排法：项不比天多时一天一项、均匀隔开；多时每天几项（与后端 plan_passages::spread 一致） */
export const spreadTasks = (tasks: number, days: number): { interval: number; perDay: number } =>
  tasks === 0 ? { interval: DEFAULT_PASSAGE_INTERVAL, perDay: 1 } : tasks <= days ? { interval: Math.min(30, Math.max(1, Math.floor(days / tasks))), perDay: 1 } : { interval: 1, perDay: Math.min(20, Math.ceil(tasks / days)) };

/** 一篇短文的练习说明：「阅读 → 词汇理解」，或只朗读 / 看视频跟读；都没有时「还没选题」 */
export const practiceSummary = (d: PlanPassageDraft) => {
  const tasks = toPassageInputs([d]);
  if (tasks.length === 0) return '还没选题';
  if (tasks.length === 1 && tasks[0].setId == null && !tasks[0].pending) return readOnlyLabel(d.isVideo);
  return tasks.map((t) => `${MODE_LABEL[t.mode ?? 'reading']}${t.pending ? '（待出题）' : ''}`).join(' → ');
};

/** 不用题组的任务：短文只朗读，视频切片看视频跟读 */
export const readOnlyLabel = (isVideo?: boolean) => (isVideo ? '看视频跟读' : '只朗读');

/** 任务说明：题组 + 方式，或只朗读 / 看视频跟读；等待出题的是「方式 · 正在出题」 */
export const taskLabel = (setName: string | null | undefined, setId: number | null, mode: PassageMode, isVideo?: boolean, awaiting?: boolean) =>
  awaiting ? `${MODE_LABEL[mode]} · 正在出题` : setId === null ? readOnlyLabel(isVideo) : `${setName ?? '题组'} · ${MODE_LABEL[mode]}`;

/** 计划短文任务的状态显示 */
export const PASSAGE_STATUS: Record<PlanPassageStatus, { label: string; className: string }> = {
  completed: { label: '已完成', className: 'bg-success-soft text-success' },
  due: { label: '今天', className: 'bg-accent text-accent-foreground' },
  overdue: { label: '逾期', className: 'bg-warning-soft text-warning' },
  upcoming: { label: '未开始', className: 'bg-secondary text-muted-foreground' },
};

export interface PlanPassagePickerProps {
  /** 已选短文（顺序即排期顺序） */
  items: PlanPassageDraft[];
  onChange: (items: PlanPassageDraft[]) => void;
  /** 可加入的短文（null 表示加载中） */
  candidates: PlanPassageCandidate[] | null;
  /** 可加入的词汇本（有词汇理解题的，D69） */
  wordBooks?: PlanWordBookCandidate[];
  /** 每一项的排期说明（如“第 3 天”“10月9日”），显示在行内 */
  notes?: (string | null)[];
  /** 相关度说明的对象，如“所选词汇本” / “计划” */
  overlapLabel?: string;
  /** 短文库为空时去新建短文 */
  onCreatePassage?: () => void;
  disabled?: boolean;
  /** 「添加短文」按钮靠右（放在靠右对齐的设置行里） */
  alignEnd?: boolean;
  /** 不显示「添加」（新建计划在素材列表里选） */
  hideAdd?: boolean;
  /** 这一项还没有可做的题：就地出题（D69） */
  onGenerate?: (item: PlanPassageDraft) => void;
  /** 这一项正在出题 */
  generating?: (item: PlanPassageDraft) => boolean;
}

/**
 * 给计划挑短文：已选列表（排序、要做哪几套题、移除）+「添加短文」对话框（按与单词的相关度排序）。
 * 新建计划与计划设置共用（C4，DECISIONS D29）。
 */
export const PlanPassagePicker: React.FC<PlanPassagePickerProps> = ({ items, onChange, candidates, wordBooks = [], notes, overlapLabel = '所选单词', onCreatePassage, disabled, alignEnd, hideAdd, onGenerate, generating }) => {
  const [adding, setAdding] = useState(false);
  const chosenIds = useMemo(() => new Set(items.filter((i) => !i.wordBookId).map((i) => i.passageId)), [items]);
  const chosenBooks = useMemo(() => new Set(items.map((i) => i.wordBookId).filter((id): id is number => Boolean(id))), [items]);

  const update = (index: number, patch: Partial<PlanPassageDraft>) => onChange(items.map((it, i) => (i === index ? { ...it, ...patch } : it)));
  const move = (index: number, delta: number) => {
    const next = [...items];
    const [it] = next.splice(index, 1);
    next.splice(index + delta, 0, it);
    onChange(next);
  };
  const remove = (index: number) => onChange(items.filter((_, i) => i !== index));

  return (
    <div className={cn('flex w-full flex-col gap-2 text-left', alignEnd ? 'items-end' : 'items-start')}>
      {items.length > 0 && (
        <ol className="w-full divide-y rounded-lg border">
          {items.map((it, i) => (
            <li key={draftKey(it)} className="flex items-center gap-3 px-3 py-2.5">
              <span className="w-5 shrink-0 text-right text-xs text-muted-foreground tabular-nums">{i + 1}</span>
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-1.5">
                  {it.isVideo && <Clapperboard className="size-3.5 shrink-0 text-muted-foreground" aria-label="场景片段" />}
                  {it.wordBookId && <BookOpen className="size-3.5 shrink-0 text-muted-foreground" aria-label="词汇本" />}
                  <span className="truncate text-sm font-medium">{it.title}</span>
                  {allDone(it) && (
                    <Badge variant="outline" className="shrink-0 border-transparent bg-success-soft font-normal text-success">
                      <Lock />
                      已完成
                    </Badge>
                  )}
                </div>
                <div className="text-xs text-muted-foreground">
                  {it.wordBookId ? `词汇本 · ${it.wordCount} 个词` : `${LEVEL_LABEL[it.level] ?? it.level} · ${it.wordCount} 词`}
                  {allDone(it) && it.completedAt
                    ? ` · ${formatDate(it.completedAt)} 完成`
                    : [it.doneSetIds.length > 0 && `完成 ${it.doneSetIds.length} / ${taskCount(it)} 项`, notes?.[i]].filter(Boolean).map((t) => ` · ${t}`).join('')}
                </div>
              </div>
              {onGenerate && toPassageInputs([it]).length === 0 && (
                <Button variant="outline" size="sm" onClick={() => onGenerate(it)} disabled={disabled || generating?.(it)}>
                  {generating?.(it) ? <Loader2 className="animate-spin" /> : <Sparkles />}
                  {generating?.(it) ? '出题中' : '出题'}
                </Button>
              )}
              <PracticeMenu item={it} onChange={(patch) => update(i, patch)} disabled={disabled || allDone(it)} />
              <div className="flex shrink-0">
                <Button variant="ghost" size="icon" className="size-7" aria-label={`上移「${it.title}」`} onClick={() => move(i, -1)} disabled={disabled || i === 0}>
                  <ArrowUp />
                </Button>
                <Button variant="ghost" size="icon" className="size-7" aria-label={`下移「${it.title}」`} onClick={() => move(i, 1)} disabled={disabled || i === items.length - 1}>
                  <ArrowDown />
                </Button>
                <Button
                  variant="ghost"
                  size="icon"
                  className="size-7"
                  aria-label={`移除「${it.title}」`}
                  title={it.doneSetIds.length > 0 ? '做过的短文不能移除' : undefined}
                  onClick={() => remove(i)}
                  disabled={disabled || it.doneSetIds.length > 0}
                >
                  <X />
                </Button>
              </div>
            </li>
          ))}
        </ol>
      )}
      {!hideAdd && (
      <Button variant="outline" size="sm" onClick={() => setAdding(true)} disabled={disabled}>
        <Plus />
        添加素材
      </Button>
      )}
      <AddPassagesDialog
        open={adding}
        onClose={() => setAdding(false)}
        candidates={candidates}
        wordBooks={wordBooks.filter((b) => b.sets.some((s) => s.mode === 'vocab') && !chosenBooks.has(b.id))}
        excluded={chosenIds}
        overlapLabel={overlapLabel}
        onCreatePassage={onCreatePassage}
        onAdd={(picked, books) => {
          onChange([...items, ...picked.map(draftFromCandidate), ...books.map(draftFromWordBook)]);
          setAdding(false);
        }}
      />
    </div>
  );
};

/** 这篇短文有几项练习（只朗读算一项） */
const taskCount = (d: PlanPassageDraft) => Math.max(1, toPassageInputs([d]).length);
/** 这篇短文的练习都做完了 */
const allDone = (d: PlanPassageDraft) => d.doneSetIds.length > 0 && d.doneSetIds.length >= taskCount(d);

/**
 * 一篇短文要做哪几套题：下拉里勾选题组（可多选，按练习顺序列出），最后一项是只朗读（与题组互斥，都不选时就是它）。
 * 做过的不能取消。
 */
const PracticeMenu: React.FC<{ item: PlanPassageDraft; onChange: (patch: Partial<PlanPassageDraft>) => void; disabled?: boolean }> = ({ item, onChange, disabled }) => {
  const readDone = item.doneSetIds.includes(null);
  const doneSets = item.doneSetIds.filter((id): id is number => id !== null);
  const pending = item.pendingModes ?? [];
  const toggle = (id: number) => onChange({ setIds: item.setIds.includes(id) ? item.setIds.filter((x) => x !== id) : [...item.setIds, id] });
  const togglePending = (mode: PassageMode) => onChange({ pendingModes: pending.includes(mode) ? pending.filter((m) => m !== mode) : [...pending, mode] });
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild disabled={disabled}>
        <Button variant="outline" size="sm" className="w-44 justify-between font-normal" aria-label={`「${item.title}」做哪些练习`}>
          <span className={cn('truncate', toPassageInputs([item]).length === 0 && 'text-muted-foreground')}>{practiceSummary(item)}</span>
          <ChevronDown className="opacity-50" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-60">
        {setsInOrder(item.sets).map((s) => (
          <DropdownMenuCheckboxItem
            key={s.id}
            checked={item.setIds.includes(s.id)}
            disabled={readDone || doneSets.includes(s.id)}
            onCheckedChange={() => toggle(s.id)}
            onSelect={(e) => e.preventDefault()}
          >
            <span className="min-w-0 flex-1 truncate">
              {MODE_LABEL[s.mode]} · {s.name}
            </span>
            {doneSets.includes(s.id) && <span className="text-xs text-muted-foreground">已完成</span>}
          </DropdownMenuCheckboxItem>
        ))}
        {(item.generatable ?? []).map((mode) => (
          <DropdownMenuCheckboxItem key={`pending-${mode}`} checked={pending.includes(mode)} onCheckedChange={() => togglePending(mode)} onSelect={(e) => e.preventDefault()}>
            <span className="min-w-0 flex-1 truncate">{MODE_LABEL[mode]}</span>
            <span className="text-xs text-muted-foreground">建好后自动出题</span>
          </DropdownMenuCheckboxItem>
        ))}
        {item.sets.length === 0 && (item.generatable ?? []).length === 0 && !canReadOnly(item) && <div className="px-2 py-1.5 text-sm text-muted-foreground">还没有题</div>}
        {canReadOnly(item) && (
          <>
            {(item.sets.length > 0 || (item.generatable ?? []).length > 0) && <DropdownMenuSeparator />}
            <DropdownMenuCheckboxItem
              checked={item.setIds.length === 0 && pending.length === 0}
              disabled={doneSets.length > 0 || (item.setIds.length === 0 && pending.length === 0)}
              onCheckedChange={() => onChange({ setIds: [], pendingModes: [] })}
              onSelect={(e) => e.preventDefault()}
            >
              <span className="flex-1">{readOnlyLabel(item.isVideo)}</span>
              {readDone && <span className="text-xs text-muted-foreground">已完成</span>}
            </DropdownMenuCheckboxItem>
          </>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  );
};

/** 从短文库挑短文：搜索 + 多选；按相关度排序（后端已排好） */
const AddPassagesDialog: React.FC<{
  open: boolean;
  onClose: () => void;
  candidates: PlanPassageCandidate[] | null;
  /** 可加的词汇本（有词汇理解题、还没加的） */
  wordBooks: PlanWordBookCandidate[];
  excluded: Set<number>;
  overlapLabel: string;
  onCreatePassage?: () => void;
  onAdd: (picked: PlanPassageCandidate[], books: PlanWordBookCandidate[]) => void;
}> = ({ open, onClose, candidates, wordBooks, excluded, overlapLabel, onCreatePassage, onAdd }) => {
  const [query, setQuery] = useState('');
  const [kind, setKind] = useState<'all' | 'text' | 'video' | 'book'>('all');
  const [picked, setPicked] = useState<number[]>([]);
  const [pickedBooks, setPickedBooks] = useState<number[]>([]);

  const available = (candidates ?? []).filter((c) => !excluded.has(c.passage.id));
  const q = query.trim().toLowerCase();
  const shownBooks = kind === 'all' || kind === 'book' ? wordBooks.filter((b) => !q || b.title.toLowerCase().includes(q)) : [];
  const toggleBook = (id: number) => setPickedBooks((p) => (p.includes(id) ? p.filter((x) => x !== id) : [...p, id]));
  const hasVideo = available.some((c) => c.passage.origin === 'video');
  const shown = available.filter(
    (c) =>
      kind !== 'book' &&
      (kind === 'all' || (kind === 'video') === (c.passage.origin === 'video')) &&
      (!q ||
        c.passage.title.toLowerCase().includes(q) ||
        c.passage.targetWords.some((w) => w.word.toLowerCase().includes(q)) ||
        c.passage.tags.some((t) => t.name.toLowerCase().includes(q)))
  );

  const toggle = (id: number) => setPicked((p) => (p.includes(id) ? p.filter((x) => x !== id) : [...p, id]));
  const close = () => {
    setPicked([]);
    setPickedBooks([]);
    setQuery('');
    setKind('all');
    onClose();
  };

  return (
    <Dialog open={open} onOpenChange={(o) => !o && close()}>
      <DialogContent className="sm:max-w-2xl" aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>添加素材</DialogTitle>
        </DialogHeader>
        {candidates === null ? (
          <div className="space-y-2">
            {[0, 1, 2].map((i) => (
              <Skeleton key={i} className="h-14 w-full" />
            ))}
          </div>
        ) : available.length === 0 && wordBooks.length === 0 ? (
          <div className="flex flex-col items-center gap-2 rounded-lg border border-dashed px-4 py-10 text-center">
            <FileText className="size-5 text-muted-foreground" />
            <p className="text-sm text-muted-foreground">{candidates.length === 0 ? '短文库里还没有短文' : '短文库里的短文都已经加进来了'}</p>
            {candidates.length === 0 && onCreatePassage && (
              <Button size="sm" variant="outline" onClick={onCreatePassage}>
                去新建短文
              </Button>
            )}
          </div>
        ) : (
          <div className="space-y-3">
            <div className="flex items-center gap-2">
              <div className="relative flex-1">
                <Search className="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground" />
                <Input value={query} onChange={(e) => setQuery(e.target.value)} placeholder="按标题、单词或标签搜索" aria-label="搜索短文" className="pl-8" />
              </div>
              {(hasVideo || wordBooks.length > 0) && (
                <ToggleGroup type="single" value={kind} onValueChange={(v) => v && setKind(v as typeof kind)} className="rounded-lg bg-muted p-0.5" aria-label="类型">
                  {(
                    [
                      ['all', '全部'],
                      ['text', '短文'],
                      ...(hasVideo ? [['video', '场景片段'] as const] : []),
                      ...(wordBooks.length > 0 ? [['book', '词汇本'] as const] : []),
                    ] as const
                  ).map(([v, label]) => (
                    <ToggleGroupItem key={v} value={v} className="h-8 rounded-md px-3 text-sm data-[state=on]:bg-background data-[state=on]:shadow-sm">
                      {label}
                    </ToggleGroupItem>
                  ))}
                </ToggleGroup>
              )}
            </div>
            <ul className="max-h-[50vh] divide-y overflow-y-auto rounded-lg border">
              {shownBooks.map((b) => {
                const checked = pickedBooks.includes(b.id);
                return (
                  <li key={`b${b.id}`}>
                    <label className={cn('flex cursor-default items-start gap-3 px-3 py-2.5 hover:bg-muted/50', checked && 'bg-accent/40')}>
                      <Checkbox checked={checked} onCheckedChange={() => toggleBook(b.id)} className="mt-0.5" />
                      <span className="min-w-0 flex-1">
                        <span className="flex items-center gap-1.5 text-sm font-medium">
                          <BookOpen className="size-3.5 shrink-0 text-muted-foreground" aria-label="词汇本" />
                          <span className="truncate">{b.title}</span>
                        </span>
                        <span className="block text-xs text-muted-foreground">
                          词汇本 · {b.wordCount} 个词 · {b.sets.length} 套词汇理解题
                        </span>
                      </span>
                    </label>
                  </li>
                );
              })}
              {shown.map((c) => {
                const checked = picked.includes(c.passage.id);
                return (
                  <li key={c.passage.id}>
                    <label className={cn('flex cursor-default items-start gap-3 px-3 py-2.5 hover:bg-muted/50', checked && 'bg-accent/40')}>
                      <Checkbox checked={checked} onCheckedChange={() => toggle(c.passage.id)} className="mt-0.5" />
                      <span className="min-w-0 flex-1">
                        <span className="flex items-center gap-1.5 text-sm font-medium">
                          {c.passage.origin === 'video' && <Clapperboard className="size-3.5 shrink-0 text-muted-foreground" aria-label="场景片段" />}
                          <span className="truncate">{c.passage.title}</span>
                        </span>
                        <span className="block text-xs text-muted-foreground">
                          {LEVEL_LABEL[c.passage.level] ?? c.passage.level} · {c.passage.wordCount} 词 · {c.sets.length > 0 ? `${c.sets.length} 套题` : '没有题'}
                        </span>
                      </span>
                      {c.overlap > 0 && (
                        <Badge variant="secondary" className="shrink-0 font-normal">
                          含{overlapLabel} {c.overlap} 个
                        </Badge>
                      )}
                    </label>
                  </li>
                );
              })}
              {shown.length === 0 && shownBooks.length === 0 && <li className="px-3 py-8 text-center text-sm text-muted-foreground">没有找到匹配的素材</li>}
            </ul>
          </div>
        )}
        <DialogFooter>
          <Button variant="outline" onClick={close}>
            取消
          </Button>
          <Button
            onClick={() => {
              const byId = new Map(available.map((c) => [c.passage.id, c]));
              onAdd(
                picked.map((id) => byId.get(id)).filter((c): c is PlanPassageCandidate => Boolean(c)),
                wordBooks.filter((b) => pickedBooks.includes(b.id))
              );
              setPicked([]);
              setPickedBooks([]);
              setQuery('');
            }}
            disabled={picked.length + pickedBooks.length === 0}
          >
            添加{picked.length + pickedBooks.length > 0 ? ` ${picked.length + pickedBooks.length} 个` : ''}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
};
