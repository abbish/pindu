import React, { useState } from 'react';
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

const MODES: { value: DialogueMode; label: string; hint: string }[] = [
  { value: 'auto', label: '让老师决定', hint: '老师看素材选一种' },
  { value: 'roleplay', label: '情景对话', hint: '你和老师各演一个角色' },
  { value: 'chat', label: '聊聊内容', hint: '像课后聊天一样聊这篇' },
];

/** 一次练习的简短说明：日期、用上了几个词 */
export function sessionLine(s: DialogueSession): string {
  const used = s.targets.filter((t) => s.uses.some((u) => u.word === t.word)).length;
  return `${formatDateTime(s.startedAt)} · 说了 ${s.sentences} 句 · 用上 ${used} / ${s.targets.length} 个词`;
}

/** 最多选几个词（与后端一致） */
const MAX_WORDS = 10;

/**
 * 开始前：这次要用的词（默认按学习情况挑好，可以增删）、玩法；有没结束的练习可以接着练。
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
  const toggle = (word: string) =>
    setWords((list) => (list.includes(word) ? list.filter((w) => w !== word) : list.length >= MAX_WORDS ? list : [...list, word]));

  if (prep.candidates.length === 0) {
    return (
      <Card className="mx-auto mt-10 w-full max-w-2xl">
        <CardHeader>
          <CardTitle>还不能开始对话练习</CardTitle>
          <CardDescription>
            《{prep.title}》还没有要学的词。先在{prep.kindLabel === '词汇本' ? '词汇本里加几个词' : '「词汇」里加几个要学的词'}，再来和老师用它们聊天。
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
            <CardTitle className="truncate">和老师聊聊《{prep.title}》</CardTitle>
            <CardDescription>用这次的词跟 AI 老师对话：说对了会点亮，说得不地道老师会帮你改。想说多久就说多久。</CardDescription>
          </div>
        </div>
      </CardHeader>
      <CardContent className="flex flex-col gap-6">
        {unfinished && (
          <div className="flex items-center gap-3 rounded-lg border bg-muted/40 p-3">
            <History className="size-4 shrink-0 text-muted-foreground" />
            <div className="min-w-0 flex-1 text-sm">
              <div className="font-medium">上次的练习还没结束</div>
              <div className="truncate text-muted-foreground">{sessionLine(unfinished)}</div>
            </div>
            <Button variant="outline" onClick={() => onResume(unfinished.id)} disabled={starting}>
              接着练
            </Button>
          </div>
        )}

        <section className="flex flex-col gap-2">
          <div className="flex items-baseline justify-between">
            <h3 className="text-sm font-medium">这次要用的词</h3>
            <span className="text-xs text-muted-foreground">
              已选 {words.length} 个 · 点一下选上或去掉
            </span>
          </div>
          <div className="flex flex-wrap gap-2">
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
          <h3 className="text-sm font-medium">怎么聊</h3>
          <ToggleGroup
            type="single"
            variant="outline"
            value={mode}
            onValueChange={(v) => v && setMode(v as DialogueMode)}
            className="grid w-full grid-cols-3"
          >
            {MODES.map((m) => (
              <ToggleGroupItem key={m.value} value={m.value} className="flex h-auto flex-col items-start gap-0.5 px-3 py-2 text-left">
                <span className="text-sm font-medium">{m.label}</span>
                <span className="text-xs font-normal text-muted-foreground">{m.hint}</span>
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
        </section>

        {done.length > 0 && (
          <section className="flex flex-col gap-1">
            <h3 className="text-sm font-medium">最近的练习</h3>
            {done.map((s) => (
              <button
                key={s.id}
                type="button"
                onClick={() => onResume(s.id)}
                className="flex items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-accent"
              >
                <span className="min-w-0 flex-1 truncate text-muted-foreground">{sessionLine(s)}</span>
                <span className="shrink-0 text-xs text-primary">看看小结</span>
              </button>
            ))}
          </section>
        )}

        <div className="flex items-center justify-end gap-3">
          <Button size="lg" disabled={words.length === 0 || starting} onClick={() => onStart(words, mode)}>
            {starting ? <Loader2 className="animate-spin" /> : <MessagesSquare />}
            开始对话
          </Button>
        </div>
      </CardContent>
    </Card>
  );
};
