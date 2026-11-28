import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { ArrowDown, ArrowUp, Flag, Lightbulb, Loader2, Square, Volume2, VolumeX } from 'lucide-react';
import { PracticeFrame } from '@/components/PracticeFrame';
import { PageError } from '@/components/PageError';
import { MicButton } from '@/components/MicButton';
import { Button } from '@/components/ui/button';
import { Textarea } from '@/components/ui/textarea';
import { useAudioPlayer } from '@/hooks/useAudioPlayer';
import { useImeGuard } from '@/hooks/useImeGuard';
import { dialogueService } from '@/services/dialogueService';
import type { NavigateFn, RouteParams } from '@/navigation';
import type { DialogueMode, DialoguePreparation } from '@/types/dialogue';
import { readSentence, speakableText, usedInDraft } from '@/utils/dialogueTranscript';
import { notifyGrowthChanged } from '@/utils/badges';
import { AgentTurnView, NoticeRow, UserBubble } from './tutor/TurnViews';
import { useStickToBottom } from './tutor/useStickToBottom';
import { useDialogue } from './dialogue/useDialogue';
import { useActiveTime } from './dialogue/useActiveTime';
import { StartCard } from './dialogue/StartCard';
import { CardNote, WordPanel } from './dialogue/WordPanel';
import { ReadAloudCard } from './dialogue/ReadAloudCard';

/** 自动朗读老师的话（偏好存在本机） */
const AUTO_READ_KEY = 'dialogue.autoRead';

type Props = RouteParams['dialogue-practice'] & { onNavigate: NavigateFn };

/**
 * 对话练习（D92）：用素材里的词跟 AI 老师对话。AI 老师主导对话、什么时候收尾由它判断；
 * 学生打字或说话，用上的目标词在右边点亮，老师的纠正以卡片显示在学生那句下面，收尾后右边出小结。
 */
export const DialoguePracticePage: React.FC<Props> = ({ kind, refId, dialogueId, summary, onNavigate }) => {
  const audio = useAudioPlayer();
  const chat = useDialogue();
  const stick = useStickToBottom();
  const [prep, setPrep] = useState<DialoguePreparation | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [draft, setDraft] = useState('');
  const [autoRead, setAutoRead] = useState(() => localStorage.getItem(AUTO_READ_KEY) === '1');
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const ime = useImeGuard();

  const load = useCallback(async () => {
    setError(null);
    const result = await dialogueService.prepare(kind, refId);
    if (!result.success) return setError(result.error);
    setPrep(result.data);
  }, [kind, refId]);

  useEffect(() => {
    void load();
    if (dialogueId) void chat.open(dialogueId);
  }, [load, dialogueId]);

  const record = chat.record;
  const running = chat.transcript.running;
  const turns = chat.turns;
  // 有效时长：在练的时候计时，计入学习时长
  const touch = useActiveTime(record?.id ?? null, running);
  // 老师请学生读一句（ask_to_read）：不用普通的提问卡片，单独显示跟读卡片
  const firstAsk = chat.transcript.asks[0] ?? null;
  const reading = firstAsk ? readSentence(firstAsk.title) : null;
  const drafting = useMemo(() => (record ? usedInDraft(draft, record.targets) : []), [draft, record]);

  // 练习收尾时：徽章、学习时长可能变了（「对话」徽章升级时弹出庆祝）
  const status = record?.status;
  const wasActive = useRef(false);
  useEffect(() => {
    if (status === 'active') wasActive.current = true;
    else if (status === 'completed' && wasActive.current) {
      wasActive.current = false;
      notifyGrowthChanged();
    }
  }, [status]);

  // 老师说完一轮：自动朗读（只读英文）
  const lastRead = useRef<string | null>(null);
  useEffect(() => {
    const last = turns[turns.length - 1];
    if (!autoRead || running || last?.role !== 'agent' || last.running || lastRead.current === last.key) return;
    lastRead.current = last.key;
    const text = speakableText(
      last.items
        .filter((i) => i.kind === 'text')
        .map((i) => (i.kind === 'text' ? i.text : ''))
        .join('\n')
    );
    if (text) void audio.playSentence(text).catch(() => {});
  }, [turns, running, autoRead, audio]);
  // 打开一次已有的练习时，已经说过的那些不读
  useEffect(() => {
    if (!chat.opening) {
      const last = turns[turns.length - 1];
      if (last?.role === 'agent' && !last.running && lastRead.current === null) lastRead.current = last.key;
    }
  }, [chat.opening]);

  const exit = () => {
    audio.stop();
    if (summary) onNavigate('today-summary', summary);
    else if (kind === 'word_book') onNavigate('wordbook-detail', { id: refId });
    else onNavigate('passage-detail', { passageId: refId, clip: prep?.kindLabel === '场景片段' || undefined });
  };

  const start = async (words: string[], mode: DialogueMode) => {
    lastRead.current = null;
    if (await chat.start({ kind, refId, words, mode })) stick.scrollToBottom();
  };

  const send = async () => {
    const text = draft;
    if (!text.trim() || running) return;
    audio.stop();
    setDraft('');
    stick.scrollToBottom(true);
    if (!(await chat.send(text))) setDraft(text);
  };

  const again = () => {
    void load();
    chat.reset();
    setDraft('');
  };

  const toggleAutoRead = () => {
    setAutoRead((on) => {
      localStorage.setItem(AUTO_READ_KEY, on ? '0' : '1');
      if (on) audio.stop();
      return !on;
    });
  };

  const center = (
    <div className="min-w-0 truncate text-sm font-medium">
      对话练习{prep ? ` · 《${prep.title}》` : record ? ` · 《${record.title}》` : ''}
    </div>
  );
  const right = record ? (
    <>
      <Button variant="ghost" size="icon" onClick={toggleAutoRead} aria-label={autoRead ? '不再自动朗读老师的话' : '自动朗读老师的话'} title={autoRead ? '自动朗读：开' : '自动朗读：关'}>
        {autoRead ? <Volume2 /> : <VolumeX />}
      </Button>
      {record.status !== 'completed' && (
        <Button variant="outline" size="sm" disabled={running} onClick={() => void chat.act('finish')}>
          <Flag />
          结束练习
        </Button>
      )}
    </>
  ) : undefined;

  // 还没开始：开始卡片
  if (!record) {
    return (
      <PracticeFrame onExit={exit} center={center}>
        <div className="px-6 pb-10">
          {error ? (
            <div className="mx-auto mt-10 max-w-2xl">
              <PageError title="无法开始对话练习" message={error} onRetry={() => void load()} back={{ label: '返回', onClick: exit }} />
            </div>
          ) : !prep || chat.opening || dialogueId ? (
            <div className="flex h-64 items-center justify-center text-muted-foreground">
              <Loader2 className="size-5 animate-spin" />
            </div>
          ) : (
            <StartCard prep={prep} starting={chat.opening} onStart={(w, m) => void start(w, m)} onResume={(id) => void chat.open(id)} />
          )}
        </div>
      </PracticeFrame>
    );
  }

  // 学生的第几句 → 那句下面的卡片
  let studentIndex = 0;
  return (
    <PracticeFrame onExit={exit} center={center} right={right}>
      <div className="flex h-full min-h-0" onPointerDownCapture={touch} onKeyDownCapture={touch}>
        <section className="relative flex min-w-0 flex-1 flex-col">
          <div ref={stick.scrollRef} onScroll={stick.onScroll} className="min-h-0 flex-1 overflow-y-auto">
            <div ref={stick.contentRef} className="mx-auto flex max-w-3xl flex-col gap-5 px-6 py-6">
              {turns.map((turn, i) => {
                if (turn.role === 'user') {
                  if (!turn.pending) studentIndex += 1;
                  const cards = turn.pending ? [] : record.cards.filter((c) => c.index === studentIndex);
                  return (
                    <div key={turn.key} className="flex flex-col gap-2">
                      <UserBubble turn={turn} />
                      {cards.map((c) => (
                        <CardNote key={`${c.index}-${c.at}`} card={c} audio={audio} />
                      ))}
                    </div>
                  );
                }
                if (turn.role === 'notice') return <NoticeRow key={turn.key} text={turn.text} />;
                const last = i === turns.length - 1;
                return (
                  <AgentTurnView
                    key={turn.key}
                    turn={turn}
                    ask={last && !reading ? firstAsk : null}
                    askCount={chat.transcript.asks.length}
                    onExpireAsk={chat.expireAsk}
                    notice={chat.transcript.notice}
                    onAnswer={(reply) => void chat.answer(reply)}
                    // 回答开头：放进输入框，学生接着说完
                    onSuggest={
                      last
                        ? (text) => {
                            setDraft(text.replace(/[…\s]+$/, ' '));
                            inputRef.current?.focus();
                          }
                        : undefined
                    }
                    onNavigate={onNavigate}
                  />
                );
              })}
              {firstAsk && reading !== null && (
                <ReadAloudCard key={firstAsk.id} sentence={reading} hint={firstAsk.placeholder} audio={audio} onAnswer={(reply) => void chat.answer(reply)} />
              )}
              {turns.length === 0 && running && (
                <div className="flex items-center gap-2 text-sm text-muted-foreground">
                  <Loader2 className="size-4 animate-spin" />
                  正在开始…
                </div>
              )}
            </div>
          </div>
          {!stick.atBottom && (
            <Button
              variant="outline"
              size="icon"
              className="absolute bottom-36 left-1/2 size-8 -translate-x-1/2 rounded-full bg-background shadow-md"
              aria-label="回到最新"
              onClick={() => stick.scrollToBottom(true)}
            >
              <ArrowDown />
            </Button>
          )}

          <div className="border-t bg-background px-6 py-3">
            <div className="mx-auto flex max-w-3xl flex-col gap-2">
              <div className="flex items-end gap-2 rounded-xl border bg-background p-2 focus-within:ring-2 focus-within:ring-ring/40">
                <Textarea
                  ref={inputRef}
                  value={draft}
                  onChange={(e) => setDraft(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' && !e.shiftKey && !ime.isImeEnter(e)) {
                      e.preventDefault();
                      void send();
                    }
                  }}
                  {...ime.compositionHandlers}
                  rows={2}
                  placeholder={record.status === 'completed' ? '用英语继续对话' : '用英语回答'}
                  className="max-h-40 min-h-12 flex-1 resize-none border-0 shadow-none focus-visible:ring-0"
                />
                <MicButton
                  language="en"
                  label="用英语说"
                  disabled={running}
                  onRecordingChange={(on) => {
                    touch();
                    if (on) audio.stop();
                  }}
                  onText={(text) => setDraft((d) => (d.trim() ? `${d.trim()} ${text}` : text))}
                />
                {running ? (
                  <Button size="icon" variant="outline" aria-label="停止" title="停止" onClick={() => void chat.stop()}>
                    <Square />
                  </Button>
                ) : (
                  <Button size="icon" aria-label="发送" title="发送" disabled={!draft.trim()} onClick={() => void send()}>
                    <ArrowUp />
                  </Button>
                )}
              </div>
              <div className="flex items-center gap-2 text-xs text-muted-foreground">
                <Button variant="ghost" size="sm" className="h-7 px-2" disabled={running} onClick={() => void chat.act('hint')}>
                  <Lightbulb />
                  提示
                </Button>
                {drafting.length > 0 && <span>本句用到：{drafting.join('、')}</span>}
              </div>
            </div>
          </div>
        </section>
        <WordPanel record={record} drafting={drafting} audio={audio} onAgain={again} />
      </div>
    </PracticeFrame>
  );
};
