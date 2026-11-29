import React from "react";
import {
  ArrowRight,
  Check,
  CircleDashed,
  Loader2,
  RotateCcw,
  Sparkles,
  TriangleAlert,
  X,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { SpeakButton } from "@/components/SpeakButton";
import { InlineError } from "@/components/InlineError";
import { cn } from "@/lib/utils";
import type { useAudioPlayer } from "@/hooks/useAudioPlayer";
import type { DialogueCardKind, DialogueSession } from "@/types/dialogue";
import {
  practiceWords,
  usedText,
  wordState,
  type WordState,
} from "@/utils/dialogueTranscript";
import { durationText } from "@/utils/callSpeech";
import { formatDateTime } from "@/utils/datetime";
import { NewWordsAdd } from "./NewWordsAdd";

const STATE: Record<
  WordState,
  { label: string; icon: React.ElementType; className: string }
> = {
  unused: {
    label: "未使用",
    icon: CircleDashed,
    className: "border-dashed text-muted-foreground",
  },
  used: {
    label: "已使用",
    icon: Check,
    className: "border-primary/40 bg-primary/5",
  },
  good: {
    label: "用法正确",
    icon: Check,
    className: "border-success/50 bg-success-soft",
  },
  awkward: {
    label: "不够地道",
    icon: TriangleAlert,
    className: "border-warning/50 bg-warning-soft",
  },
  wrong: {
    label: "用法有误",
    icon: X,
    className: "border-destructive/40 bg-destructive/5",
  },
};

const CARD_KIND: Record<DialogueCardKind, string> = {
  missing_word: "使用练习词汇",
  word_choice: "用词",
  grammar: "语法",
  better: "更地道的表达",
  english: "英文表达",
};

type Audio = ReturnType<typeof useAudioPlayer>;

/**
 * 一次对话练习结束后：练习词汇用得怎么样；有小结时显示老师的评价、好的表达、不自然的说法、要记住的表达、
 * 值得记下的词（可以加进词汇本）；没有小结时可以请老师「总结一下」。
 */
export const SummaryView: React.FC<{
  record: DialogueSession;
  audio: Audio;
  /** 这次通话多长（刚结束时）；回看以前的记录时用有效时长 */
  durationMs?: number;
  summarizing: boolean;
  summaryError: string | null;
  onSummarize?: () => void;
  onAgain: () => void;
  onExit: () => void;
}> = ({
  record,
  audio,
  durationMs,
  summarizing,
  summaryError,
  onSummarize,
  onAgain,
  onExit,
}) => {
  const summary = record.summary;
  const words = practiceWords(record.targets, record.uses).words;
  const used = usedText(record.targets, record.uses);
  const ms = durationMs ?? record.activeMs;
  return (
    <div className="mx-auto flex max-w-2xl flex-col gap-6 px-6 py-8">
      <header className="flex flex-col gap-1">
        <h2 className="text-xl font-semibold">练习小结</h2>
        <div className="text-sm text-muted-foreground">
          《{record.title}》 · {formatDateTime(record.startedAt)}
          {ms > 0 && ` · ${durationText(ms)}`} · {record.sentences} 句
          {used && ` · ${used}`}
        </div>
      </header>

      {summary ? (
        <section className="flex flex-col gap-2 rounded-xl border bg-background p-4">
          <p>{summary.comment}</p>
          {summary.nextTime && (
            <p className="text-sm text-muted-foreground">{summary.nextTime}</p>
          )}
        </section>
      ) : summarizing ? (
        <div className="flex items-center gap-2 rounded-xl border bg-muted/30 p-4 text-sm text-muted-foreground">
          <Loader2 className="size-4 animate-spin" />
          AI 老师正在总结…
        </div>
      ) : (
        onSummarize &&
        record.sentences > 0 && (
          <div className="flex flex-col gap-2 rounded-xl border bg-muted/30 p-4">
            <div className="flex items-center justify-between gap-3">
              <span className="text-sm text-muted-foreground">
                这次还没有小结。
              </span>
              <Button size="sm" onClick={onSummarize}>
                <Sparkles />
                总结一下
              </Button>
            </div>
            {summaryError && (
              <InlineError title="无法生成小结">{summaryError}</InlineError>
            )}
          </div>
        )
      )}

      {words.length > 0 && (
        <section className="flex flex-col gap-2">
          <h3 className="text-sm font-medium">练习词汇</h3>
          <ul className="grid grid-cols-2 gap-2 max-sm:grid-cols-1">
            {words.map((t) => {
              const state = wordState(t.word, record.uses);
              const s = STATE[state];
              const Icon = s.icon;
              return (
                <li
                  key={t.word}
                  className={cn(
                    "flex items-center gap-2 rounded-lg border px-3 py-2",
                    s.className,
                  )}
                >
                  <Icon className="size-4 shrink-0" />
                  <span className="font-medium">{t.word}</span>
                  <span className="min-w-0 flex-1 truncate text-xs text-muted-foreground">
                    {t.meaning}
                  </span>
                  <span className="shrink-0 text-xs text-muted-foreground">
                    {s.label}
                  </span>
                </li>
              );
            })}
          </ul>
        </section>
      )}

      {summary && summary.highlights.length > 0 && (
        <section className="flex flex-col gap-2">
          <h3 className="text-sm font-medium">好的表达</h3>
          {/* 同一句用对了几个词：只显示一次，说明合在一起 */}
          {summary.highlights
            .filter(
              (h, i, all) => all.findIndex((x) => x.index === h.index) === i,
            )
            .map((h) => {
              const notes = summary.highlights
                .filter((x) => x.index === h.index && x.note)
                .map((x) => x.note);
              return (
                <div
                  key={h.index}
                  className="rounded-lg border bg-success-soft/40 px-3 py-2 text-sm"
                >
                  <div className="select-text">“{h.sentence}”</div>
                  {notes.length > 0 && (
                    <div className="text-xs text-muted-foreground">
                      {notes.join(" ")}
                    </div>
                  )}
                </div>
              );
            })}
        </section>
      )}

      {record.cards.length > 0 && (
        <section className="flex flex-col gap-2">
          <h3 className="text-sm font-medium">可以说得更好</h3>
          {record.cards.map((c) => {
            const speak = audio.speak(c.better, { kind: "sentence" });
            return (
              <div
                key={`${c.index}-${c.at}`}
                className="flex items-start gap-2 rounded-lg border px-3 py-2 text-sm"
              >
                <div className="min-w-0 flex-1">
                  <div className="text-xs text-muted-foreground">
                    {CARD_KIND[c.kind]}
                  </div>
                  <div className="flex flex-wrap items-center gap-1.5">
                    <span className="select-text text-muted-foreground line-through decoration-muted-foreground/50">
                      {c.original}
                    </span>
                    <ArrowRight className="size-3.5 text-muted-foreground" />
                    <span className="select-text font-medium">{c.better}</span>
                  </div>
                  {c.note && (
                    <div className="text-xs text-muted-foreground">
                      {c.note}
                    </div>
                  )}
                </div>
                <SpeakButton
                  status={speak.status}
                  onClick={speak.onClick}
                  label="朗读"
                  variant="ghost"
                  size="icon"
                  className="size-7"
                />
              </div>
            );
          })}
        </section>
      )}

      {summary && summary.remember.length > 0 && (
        <section className="flex flex-col gap-2">
          <h3 className="text-sm font-medium">需要记住的表达</h3>
          {summary.remember.map((r) => {
            const speak = audio.speak(r.say, { kind: "sentence" });
            return (
              <div
                key={r.say}
                className="flex items-start gap-2 rounded-lg border px-3 py-2 text-sm"
              >
                <div className="min-w-0 flex-1">
                  <div className="select-text font-medium">{r.say}</div>
                  {r.note && (
                    <div className="text-xs text-muted-foreground">
                      {r.note}
                    </div>
                  )}
                </div>
                <SpeakButton
                  status={speak.status}
                  onClick={speak.onClick}
                  label="朗读"
                  variant="ghost"
                  size="icon"
                  className="size-7"
                />
              </div>
            );
          })}
        </section>
      )}

      {record.newWords.length > 0 && (
        <section className="flex flex-col gap-2">
          <h3 className="text-sm font-medium">补充词汇</h3>
          <NewWordsAdd
            words={record.newWords}
            defaultBookId={
              record.kind === "word_book" ? record.refId : undefined
            }
          />
        </section>
      )}

      <div className="flex justify-end gap-2">
        <Button variant="outline" onClick={onExit}>
          返回
        </Button>
        <Button onClick={onAgain}>
          <RotateCcw />
          再练一次
        </Button>
      </div>
    </div>
  );
};
