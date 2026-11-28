import React, { useMemo, useState } from 'react';
import { GraduationCap, History, Loader2, MessagesSquare } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import { cn } from '@/lib/utils';
import { formatDateTime } from '@/utils/datetime';
import type { DialogueMode, DialoguePreparation, DialogueSession, DialogueWordStatus } from '@/types/dialogue';

/** 学生对一个词的情况：说法与颜色（词卡共用） */
export const WORD_STATUS: Record<DialogueWordStatus, { label: string; className: string }> = {
  trouble: { label: '常错', className: 'text-destructive' },
  weak: { label: '没记牢', className: 'text-warning' },
  new: { label: '没练过', className: 'text-muted-foreground' },
  mastered: { label: '已掌握', className: 'text-success' },
};

const MODES: { value: DialogueMode; label: string }[] = [
  { value: 'auto', label: '由 AI 老师选择' },
  { value: 'roleplay', label: '情景对话' },
  { value: 'chat', label: '内容讨论' },
];

/** 按学习情况快速选词的分组顺序 */
const STATUS_ORDER: DialogueWordStatus[] = ['trouble', 'weak', 'new', 'mastered'];

/** 一次练习的简短说明：日期、用上了几个词、几句 */
export function sessionLine(s: DialogueSession): string {
  const used = s.targets.filter((t) => s.uses.some((u) => u.word === t.word)).length;
  return `${formatDateTime(s.startedAt)} · 用上 ${used}/${s.targets.length} 个词 · ${s.sentences} 句`;
}

/**
 * 开始前：练习词汇（默认按学习情况推荐，可全选、清空、按学习情况整组选，也可逐个增删，不限个数）、对话方式；有没结束的练习可以继续。
 */
export const StartCard: React.FC<{
  prep: DialoguePreparation;
  starting: boolean;
  onStart: (words: string[], mode: DialogueMode) => void;
  onResume: (id: string) => void;
}> = ({ prep, starting, onStart, onResume }) => {
  const [words, setWords] = useState<string[]>(prep.defaults);
  const [mode, setMode] = useState<DialogueMode>(prep.kindLabel === '短文' ? 'chat' : 'roleplay');
  const unfinished = prep.recent.find((s) => s.status === 'active' && s.sentences > 0);
  const done = prep.recent.filter((s) => s.status === 'completed' && s.summary).slice(0, 3);
  // 按素材顺序保存选中的词（发给后端的顺序与界面一致）
  const order = (picked: Set<string>) => prep.candidates.map((t) => t.word).filter((w) => picked.has(w));
  const toggle = (word: string) =>
    setWords((list) => {
      const picked = new Set(list);
      if (!picked.delete(word)) picked.add(word);
      return order(picked);
    });
  const groups = useMemo(
    () =>
      STATUS_ORDER.map((status) => ({ status, words: prep.candidates.filter((t) => t.status === status).map((t) => t.word) })).filter(
        (g) => g.words.length > 0
      ),
    [prep.candidates]
  );
  const toggleGroup = (group: string[]) =>
    setWords((list) => {
      const picked = new Set(list);
      const all = group.every((w) => picked.has(w));
      group.forEach((w) => (all ? picked.delete(w) : picked.add(w)));
      return order(picked);
    });

  if (prep.candidates.length === 0) {
    return (
      <Card className="mx-auto mt-10 w-full max-w-2xl">
        <CardHeader>
          <CardTitle>无法开始对话练习</CardTitle>
          <CardDescription>
            {prep.kindLabel}《{prep.title}》还没有词汇。
          </CardDescription>
        </CardHeader>
      </Card>
    );
  }

  return (
    <Card className="mx-auto mt-10 w-full max-w-2xl">
      <CardHeader>
        <div className="flex items-center gap-3">
          <span className="flex size-10 items-center justify-center rounded-full bg-accent text-accent-foreground">
            <GraduationCap className="size-5" />
          </span>
          <div className="min-w-0">
            <CardTitle>开始对话练习</CardTitle>
            <CardDescription className="truncate">
              {prep.kindLabel}《{prep.title}》
            </CardDescription>
          </div>
        </div>
      </CardHeader>
      <CardContent className="flex flex-col gap-6">
        {unfinished && (
          <div className="flex items-center gap-3 rounded-lg border bg-muted/40 p-3">
            <History className="size-4 shrink-0 text-muted-foreground" />
            <div className="min-w-0 flex-1 text-sm">
              <div className="font-medium">有未结束的练习</div>
              <div className="truncate text-muted-foreground">{sessionLine(unfinished)}</div>
            </div>
            <Button variant="outline" onClick={() => onResume(unfinished.id)} disabled={starting}>
              继续练习
            </Button>
          </div>
        )}

        <section className="flex flex-col gap-2">
          <div className="flex items-baseline justify-between">
            <h3 className="text-sm font-medium">练习词汇</h3>
            <span className="text-xs text-muted-foreground">
              已选 {words.length}/{prep.candidates.length}
            </span>
          </div>
          <div className="flex flex-wrap items-center gap-1.5">
            <Button size="sm" variant="outline" className="h-7" onClick={() => setWords(prep.defaults)} title="按学习情况推荐">
              推荐
            </Button>
            <Button size="sm" variant="outline" className="h-7" onClick={() => setWords(prep.candidates.map((t) => t.word))}>
              全选
            </Button>
            <Button size="sm" variant="outline" className="h-7" disabled={words.length === 0} onClick={() => setWords([])}>
              清空
            </Button>
            {groups.length > 1 && <span className="mx-1 h-4 w-px bg-border" />}
            {groups.length > 1 &&
              groups.map((g) => {
                const all = g.words.every((w) => words.includes(w));
                return (
                  <Button
                    key={g.status}
                    size="sm"
                    variant="outline"
                    aria-pressed={all}
                    className={cn('h-7', all && 'border-primary bg-primary/10')}
                    onClick={() => toggleGroup(g.words)}
                  >
                    <span className={WORD_STATUS[g.status].className}>{WORD_STATUS[g.status].label}</span>
                    <span className="text-muted-foreground">{g.words.length}</span>
                  </Button>
                );
              })}
          </div>
          <div className="flex max-h-72 flex-wrap gap-2 overflow-y-auto py-1">
            {prep.candidates.map((t) => {
              const on = words.includes(t.word);
              const status = WORD_STATUS[t.status];
              return (
                <button
                  key={t.word}
                  type="button"
                  onClick={() => toggle(t.word)}
                  aria-pressed={on}
                  title={t.meaning || undefined}
                  className={cn(
                    'flex items-center gap-1.5 rounded-full border px-3 py-1 text-sm transition-colors',
                    on ? 'border-primary bg-primary/10 text-foreground' : 'text-muted-foreground hover:bg-accent'
                  )}
                >
                  <span className="font-medium">{t.word}</span>
                  {t.meaning && <span className="max-w-32 truncate text-xs text-muted-foreground">{t.meaning}</span>}
                  <span className={cn('text-xs', status.className)}>{status.label}</span>
                </button>
              );
            })}
          </div>
        </section>

        <section className="flex flex-col gap-2">
          <h3 className="text-sm font-medium">对话方式</h3>
          <ToggleGroup
            type="single"
            variant="outline"
            value={mode}
            onValueChange={(v) => v && setMode(v as DialogueMode)}
            className="grid w-full grid-cols-3"
          >
            {MODES.map((m) => (
              <ToggleGroupItem key={m.value} value={m.value}>
                {m.label}
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
        </section>

        {done.length > 0 && (
          <section className="flex flex-col gap-1">
            <h3 className="text-sm font-medium">练习记录</h3>
            {done.map((s) => (
              <button
                key={s.id}
                type="button"
                onClick={() => onResume(s.id)}
                className="flex items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-accent"
              >
                <span className="min-w-0 flex-1 truncate text-muted-foreground">{sessionLine(s)}</span>
                <span className="shrink-0 text-xs text-primary">查看小结</span>
              </button>
            ))}
          </section>
        )}

        <div className="flex items-center justify-end gap-3">
          <Button size="lg" disabled={words.length === 0 || starting} onClick={() => onStart(words, mode)}>
            {starting ? <Loader2 className="animate-spin" /> : <MessagesSquare />}
            开始练习
          </Button>
        </div>
      </CardContent>
    </Card>
  );
};
