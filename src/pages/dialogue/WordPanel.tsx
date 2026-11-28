import React from 'react';
import { Check, CircleDashed, Lightbulb, PartyPopper, RotateCcw, Sparkles, TriangleAlert, X } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { SpeakButton } from '@/components/SpeakButton';
import { cn } from '@/lib/utils';
import type { useAudioPlayer } from '@/hooks/useAudioPlayer';
import type { DialogueCard, DialogueCardKind, DialogueSession } from '@/types/dialogue';
import { wordState, type WordState } from '@/utils/dialogueTranscript';
import { NewWordsAdd } from './NewWordsAdd';

const STATE: Record<WordState, { label: string; icon: React.ElementType; className: string }> = {
  unused: { label: '未使用', icon: CircleDashed, className: 'border-dashed text-muted-foreground' },
  used: { label: '已使用', icon: Check, className: 'border-primary/40 bg-primary/5' },
  good: { label: '用法正确', icon: Check, className: 'border-success/50 bg-success-soft text-foreground' },
  awkward: { label: '不够地道', icon: TriangleAlert, className: 'border-warning/50 bg-warning-soft' },
  wrong: { label: '用法有误', icon: X, className: 'border-destructive/40 bg-destructive/5' },
};

const STATE_ICON_COLOR: Record<WordState, string> = {
  unused: 'text-muted-foreground',
  used: 'text-primary',
  good: 'text-success',
  awkward: 'text-warning',
  wrong: 'text-destructive',
};

export const CARD_KIND: Record<DialogueCardKind, string> = {
  missing_word: '使用练习词汇',
  word_choice: '用词',
  grammar: '语法',
  better: '更地道的表达',
  english: '英文表达',
};

type Audio = ReturnType<typeof useAudioPlayer>;

/** 对话里学生那句下面的纠正卡片 */
export const CardNote: React.FC<{ card: DialogueCard; audio: Audio }> = ({ card, audio }) => {
  const speak = audio.speak(card.better, { kind: 'sentence' });
  return (
    <div className="ml-auto flex w-fit max-w-[85%] items-start gap-2 rounded-lg border border-warning/40 bg-warning-soft px-3 py-2 text-sm">
      <Lightbulb className="mt-0.5 size-4 shrink-0 text-warning" />
      <div className="min-w-0 flex-1">
        <div className="text-xs text-muted-foreground">{CARD_KIND[card.kind]}</div>
        <div className="select-text font-medium">{card.better}</div>
        {card.note && <div className="text-muted-foreground">{card.note}</div>}
      </div>
      <SpeakButton status={speak.status} onClick={speak.onClick} label="朗读这句" variant="ghost" size="icon" className="size-7" />
    </div>
  );
};

/**
 * 右边：这次的词（没用上 → 用上 → 用对）、正在写的这句会用到哪些、值得记下的词、收尾后的小结。
 */
export const WordPanel: React.FC<{
  record: DialogueSession;
  /** 输入框里正在写的这句用到的目标词 */
  drafting: string[];
  audio: Audio;
  onAgain: () => void;
}> = ({ record, drafting, audio, onAgain }) => {
  const used = record.targets.filter((t) => wordState(t.word, record.uses) !== 'unused').length;
  const summary = record.status === 'completed' ? record.summary : null;
  return (
    <aside className="flex w-80 shrink-0 flex-col gap-6 overflow-y-auto border-l bg-muted/20 p-4">
      {summary && <SummaryCard record={record} audio={audio} onAgain={onAgain} />}

      <section className="flex flex-col gap-2">
        <div className="flex items-baseline justify-between">
          <h3 className="text-sm font-medium">练习词汇</h3>
          <span className="text-xs text-muted-foreground">
            已使用 {used}/{record.targets.length}
          </span>
        </div>
        <ul className="flex flex-col gap-2">
          {record.targets.map((t) => {
            const state = wordState(t.word, record.uses);
            const s = STATE[state];
            const Icon = s.icon;
            const note = [...record.uses].reverse().find((u) => u.word === t.word && u.note)?.note;
            const lit = drafting.includes(t.word);
            return (
              <li
                key={t.word}
                className={cn('rounded-lg border px-3 py-2 transition-colors', s.className, lit && 'ring-2 ring-primary/60')}
              >
                <div className="flex items-center gap-2">
                  <Icon className={cn('size-4 shrink-0', STATE_ICON_COLOR[state])} />
                  <span className="font-medium">{t.word}</span>
                  <span className="min-w-0 flex-1 truncate text-xs text-muted-foreground">{t.meaning}</span>
                  <span className="shrink-0 text-xs text-muted-foreground">{lit ? '本句用到' : s.label}</span>
                </div>
                {note && <div className="mt-1 text-xs text-muted-foreground">{note}</div>}
              </li>
            );
          })}
        </ul>
      </section>

      {record.newWords.length > 0 && (
        <section className="flex flex-col gap-2">
          <h3 className="text-sm font-medium">补充词汇</h3>
          {/* 收尾后可以勾选加进词汇本；练习中先列出来 */}
          {summary ? (
            <NewWordsAdd words={record.newWords} defaultBookId={record.kind === 'word_book' ? record.refId : undefined} />
          ) : (
            <ul className="flex flex-col gap-1.5">
              {record.newWords.map((w) => (
                <li key={w.word} className="rounded-lg border bg-background px-3 py-2 text-sm">
                  <span className="font-medium">{w.word}</span>
                  <span className="ml-2 text-muted-foreground">{w.meaning}</span>
                  {w.example && <div className="mt-0.5 select-text text-xs text-muted-foreground">{w.example}</div>}
                </li>
              ))}
            </ul>
          )}
        </section>
      )}

    </aside>
  );
};

/** 收尾小结：老师的评价、用得好的句子、要记住的说法（可以听）、下次试试 */
const SummaryCard: React.FC<{ record: DialogueSession; audio: Audio; onAgain: () => void }> = ({ record, audio, onAgain }) => {
  const summary = record.summary!;
  return (
    <section className="flex flex-col gap-3 rounded-xl border bg-background p-4 shadow-sm">
      <div className="flex items-center gap-2">
        <PartyPopper className="size-5 text-primary" />
        <h3 className="font-semibold">练习小结</h3>
      </div>
      <p className="text-sm">{summary.comment}</p>
      <div className="flex flex-wrap gap-1.5 text-xs">
        <span className="rounded-full bg-success-soft px-2 py-0.5">已使用 {summary.used.length} 个词</span>
        <span className="rounded-full bg-muted px-2 py-0.5">{summary.sentences} 句</span>
        {summary.unused.length > 0 && (
          <span className="rounded-full bg-muted px-2 py-0.5">
            未使用：{summary.unused.slice(0, 8).join('、')}
            {summary.unused.length > 8 && ` 等 ${summary.unused.length} 个`}
          </span>
        )}
      </div>
      {summary.highlights.length > 0 && (
        <div className="flex flex-col gap-1.5">
          <div className="flex items-center gap-1 text-xs font-medium text-muted-foreground">
            <Sparkles className="size-3.5" />
            好的表达
          </div>
          {/* 同一句用对了几个词：只显示一次，说明合在一起 */}
          {summary.highlights
            .filter((h, i, all) => all.findIndex((x) => x.index === h.index) === i)
            .map((h) => {
              const notes = summary.highlights.filter((x) => x.index === h.index && x.note).map((x) => x.note);
              return (
                <div key={h.index} className="text-sm">
                  <div className="select-text">“{h.sentence}”</div>
                  {notes.length > 0 && <div className="text-xs text-muted-foreground">{notes.join(' ')}</div>}
                </div>
              );
            })}
        </div>
      )}
      {summary.remember.length > 0 && (
        <div className="flex flex-col gap-1.5">
          <div className="text-xs font-medium text-muted-foreground">需要记住的表达</div>
          {summary.remember.map((r) => {
            const speak = audio.speak(r.say, { kind: 'sentence' });
            return (
              <div key={r.say} className="flex items-start gap-1 text-sm">
                <div className="min-w-0 flex-1">
                  <div className="select-text font-medium">{r.say}</div>
                  {r.note && <div className="text-xs text-muted-foreground">{r.note}</div>}
                </div>
                <SpeakButton status={speak.status} onClick={speak.onClick} label="朗读" variant="ghost" size="icon" className="size-7" />
              </div>
            );
          })}
        </div>
      )}
      {summary.nextTime && <p className="text-xs text-muted-foreground">{summary.nextTime}</p>}
      <Button variant="outline" onClick={onAgain}>
        <RotateCcw />
        再练一次
      </Button>
    </section>
  );
};
