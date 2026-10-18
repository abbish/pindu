import React, { useState } from 'react';
import { BookA, BookOpen, Brain, Clapperboard, FileText, Headphones, Lock, Mic, Search } from 'lucide-react';
import { Badge } from '@/components/ui/badge';
import { Checkbox } from '@/components/ui/checkbox';
import { Input } from '@/components/ui/input';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import { WordBookIcon } from '@/components/WordBookIcon/WordBookIcon';
import { LEVEL_LABEL } from '@/utils/passage';
import { cn } from '@/lib/utils';
import { PRACTICES, relevant, support, type Material, type MaterialKind, type Practice } from '@/pages/create-plan/materials';

/**
 * 学习计划的「练什么」与「用哪些素材」（D69 / D77）：新建计划页与计划设置共用同一套卡片与素材列表。
 */

const PRACTICE_ICON: Record<Practice, React.ComponentType<{ className?: string }>> = {
  words: Brain,
  reading: BookOpen,
  listening: Headphones,
  vocab: BookA,
  read: Mic,
};

export const KIND_LABEL: Record<MaterialKind, string> = { book: '词汇本', passage: '短文', clip: '场景片段' };

/** 素材行左边的图标 */
export const MaterialIcon: React.FC<{ m: Material }> = ({ m }) =>
  m.kind === 'book' ? (
    <WordBookIcon icon={m.icon} color={m.color} className="size-8" />
  ) : (
    <span className="flex size-8 shrink-0 items-center justify-center rounded-lg bg-muted text-muted-foreground">
      {m.kind === 'clip' ? <Clapperboard className="size-4" /> : <FileText className="size-4" />}
    </span>
  );

/** 素材能提供哪些所选练习：「单词拼读 · 阅读理解 · 词汇理解（自动出题）」 */
export const supportLine = (m: Material, practices: Practice[], missingNote = '（自动出题）') =>
  practices
    .filter((p) => support(m, p) !== 'na')
    .map((p) => `${PRACTICES.find((x) => x.value === p)!.label}${support(m, p) === 'missing' ? missingNote : ''}`)
    .join(' · ');

/** 「练什么」：五张卡片多选；locked 里的不能改（hint 写原因） */
export const PracticeCards: React.FC<{
  value: Practice[];
  onToggle: (p: Practice) => void;
  disabled?: boolean;
  locked?: Partial<Record<Practice, string>>;
}> = ({ value, onToggle, disabled, locked = {} }) => (
  <div className="grid grid-cols-3 gap-2" role="group" aria-label="练什么">
    {PRACTICES.map((p) => {
      const Icon = PRACTICE_ICON[p.value];
      const on = value.includes(p.value);
      const lock = locked[p.value];
      return (
        <label key={p.value} className={cn('flex cursor-default items-start gap-3 rounded-lg border p-3 transition-colors hover:bg-muted/40', on && 'border-primary/50 bg-accent/30')} title={lock}>
          <Icon className="mt-0.5 size-4 shrink-0 text-muted-foreground" />
          <span className="min-w-0 flex-1">
            <span className="block text-sm font-medium">{p.label}</span>
            <span className="block text-xs text-muted-foreground">{lock ?? p.hint}</span>
          </span>
          <Checkbox checked={on} onCheckedChange={() => onToggle(p.value)} disabled={disabled || Boolean(lock)} aria-label={p.label} />
        </label>
      );
    })}
  </div>
);

/**
 * 「用哪些素材」：搜索 + 类型筛选 + 列表（只列和所选练习相关的）。locked：已在计划里、不能在这里去掉的素材（带锁）。
 */
export const MaterialList: React.FC<{
  materials: Material[];
  practices: Practice[];
  selected: string[];
  onToggle: (key: string) => void;
  locked?: Set<string>;
  disabled?: boolean;
  /** 还没有题的练习后面怎么写（新建：建好后自动出题；设置：保存后自动出题） */
  missingNote?: string;
}> = ({ materials, practices, selected, onToggle, locked, disabled, missingNote }) => {
  const [query, setQuery] = useState('');
  const [kindFilter, setKindFilter] = useState<'all' | MaterialKind>('all');
  const shownKinds = (['book', 'passage', 'clip'] as const).filter((k) => materials.some((m) => m.kind === k && relevant(m, practices)));
  const q = query.trim().toLowerCase();
  const shown = materials.filter(
    (m) => relevant(m, practices) && (kindFilter === 'all' || m.kind === kindFilter) && (!q || m.title.toLowerCase().includes(q) || m.tags.some((t) => t.name.toLowerCase().includes(q)))
  );
  return (
    <div className="space-y-2">
      <div className="flex items-center gap-2">
        <div className="relative flex-1">
          <Search className="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground" />
          <Input value={query} onChange={(e) => setQuery(e.target.value)} placeholder="按名称或标签搜索" aria-label="搜索素材" className="pl-8" />
        </div>
        {shownKinds.length > 1 && (
          <ToggleGroup type="single" value={kindFilter} onValueChange={(v) => v && setKindFilter(v as typeof kindFilter)} className="rounded-lg bg-muted p-0.5" aria-label="类型">
            {(['all', ...shownKinds] as const).map((k) => (
              <ToggleGroupItem key={k} value={k} className="h-8 rounded-md px-3 text-sm data-[state=on]:bg-background data-[state=on]:shadow-sm">
                {k === 'all' ? '全部' : KIND_LABEL[k]}
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
        )}
      </div>
      <ul className="max-h-[420px] divide-y overflow-y-auto rounded-lg border">
        {shown.map((m) => {
          const checked = selected.includes(m.key);
          const isLocked = locked?.has(m.key);
          return (
            <li key={m.key}>
              <label className={cn('flex cursor-default items-center gap-3 px-3 py-2.5 hover:bg-muted/50', checked && 'bg-accent/40')}>
                <Checkbox checked={checked} onCheckedChange={() => onToggle(m.key)} disabled={disabled || isLocked} aria-label={`选择「${m.title}」`} />
                <MaterialIcon m={m} />
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-sm font-medium">{m.title}</span>
                  <span className="block truncate text-xs text-muted-foreground">
                    {m.kind === 'book' ? `${KIND_LABEL.book} · ${m.wordCount} 个词` : `${KIND_LABEL[m.kind]} · ${LEVEL_LABEL[m.level] ?? m.level} · ${m.wordCount} 个词汇`}
                    {' · '}
                    {supportLine(m, practices, missingNote)}
                  </span>
                </span>
                {isLocked ? (
                  <Badge variant="secondary" className="shrink-0 gap-1 font-normal">
                    <Lock className="size-3" />
                    计划里已有
                  </Badge>
                ) : (
                  m.overlap > 0 && (
                    <Badge variant="secondary" className="shrink-0 font-normal">
                      含所选词 {m.overlap} 个
                    </Badge>
                  )
                )}
              </label>
            </li>
          );
        })}
        {shown.length === 0 && <li className="px-3 py-8 text-center text-sm text-muted-foreground">没有找到匹配的素材</li>}
      </ul>
    </div>
  );
};
