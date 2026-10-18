import React, { useCallback, useEffect, useRef, useState } from 'react';
import { ArrowLeft, ArrowRight, Loader2, TriangleAlert, Volume2, X } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Card } from '@/components/ui/card';
import { Label } from '@/components/ui/label';
import { Progress } from '@/components/ui/progress';
import { Switch } from '@/components/ui/switch';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import { SpeakButton } from '@/components/SpeakButton';
import { useAudioPlayer } from '@/hooks/useAudioPlayer';
import { wordBookService } from '@/services/wordbookService';
import { dictationOrder } from '@/utils/wordDictation';
import type { Word } from '@/types';
import type { NavigateFn } from '@/navigation';

export interface WordDictationPageProps {
  bookId?: number;
  onNavigate?: NavigateFn;
}

/** 每个词读几遍 */
const REPEATS = 3;
/** 两遍之间停多久 */
const GAP_OPTIONS = [
  { seconds: 2, label: '2 秒' },
  { seconds: 4, label: '4 秒' },
  { seconds: 6, label: '6 秒' },
];
const PAGE_SIZE = 500;

const wait = (ms: number, signal: AbortSignal) =>
  new Promise<boolean>((resolve) => {
    if (signal.aborted) return resolve(false);
    const onAbort = () => {
      window.clearTimeout(timer);
      resolve(false);
    };
    // 正常等完时去掉监听（同一个 signal 一个词要等好几次，不去掉会越积越多）
    const timer = window.setTimeout(() => {
      signal.removeEventListener('abort', onAbort);
      resolve(true);
    }, ms);
    signal.addEventListener('abort', onAbort, { once: true });
  });

/**
 * 听写（线下）：每个词间隔读三遍，学习者在纸上写，写完点「下一个」；可以再听。
 * 全部听完后列出答案，自己核对。不在电脑上输入、不记成绩。
 */
export const WordDictationPage: React.FC<WordDictationPageProps> = ({ bookId, onNavigate }) => {
  const audio = useAudioPlayer();
  const [title, setTitle] = useState('');
  const [words, setWords] = useState<Word[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [shuffle, setShuffle] = useState(true);
  const [gap, setGap] = useState(GAP_OPTIONS[1].seconds);
  const [showMeaning, setShowMeaning] = useState(false);
  /** 本次听写的顺序（开始后才有） */
  const [queue, setQueue] = useState<Word[] | null>(null);
  const [index, setIndex] = useState(0);
  const [finished, setFinished] = useState(false);
  /** 正在读第几遍（0 = 没在读） */
  const [round, setRound] = useState(0);
  const abortRef = useRef<AbortController | null>(null);

  const load = useCallback(async () => {
    if (!bookId) return setError('请从词汇本进入');
    const book = await wordBookService.getWordBookById(bookId);
    if (book.success) setTitle(book.data.title);
    const all: Word[] = [];
    for (let page = 1; ; page++) {
      const r = await wordBookService.getWordsByBookId(bookId, {}, { page, page_size: PAGE_SIZE });
      if (!r.success) return setError(r.error);
      all.push(...r.data.data);
      if (r.data.data.length < PAGE_SIZE || all.length >= r.data.total) break;
    }
    setWords(all);
  }, [bookId]);

  useEffect(() => {
    void load();
  }, [load]);

  const stopReading = useCallback(() => {
    abortRef.current?.abort();
    abortRef.current = null;
    audio.stop();
    setRound(0);
  }, [audio]);

  /** 读三遍，中间停一会儿；换词、再听、离开时中止 */
  const read = useCallback(
    async (text: string) => {
      stopReading();
      const controller = new AbortController();
      abortRef.current = controller;
      for (let i = 1; i <= REPEATS; i++) {
        if (i > 1 && !(await wait(gap * 1000, controller.signal))) return;
        setRound(i);
        const ok = await audio.playWord(text, undefined, { signal: controller.signal }).catch(() => false);
        if (controller.signal.aborted) return;
        if (!ok) break;
      }
      if (abortRef.current === controller) {
        abortRef.current = null;
        setRound(0);
      }
    },
    [audio, gap, stopReading]
  );

  const word = queue && !finished ? queue[index] : undefined;

  // 换到一个词就开始读
  useEffect(() => {
    if (word) void read(word.word);
    // 只在换词时读
  }, [word?.id, index]);

  useEffect(() => () => abortRef.current?.abort(), []);

  const start = () => {
    if (!words || words.length === 0) return;
    setQueue(dictationOrder(words, shuffle));
    setIndex(0);
    setFinished(false);
  };

  const go = (delta: number) => {
    if (!queue) return;
    const next = index + delta;
    if (next < 0) return;
    if (next >= queue.length) {
      stopReading();
      setFinished(true);
      return;
    }
    setIndex(next);
  };

  const backToBook = () => {
    stopReading();
    if (bookId) onNavigate?.('wordbook-detail', { id: bookId });
    else onNavigate?.('wordbooks');
  };

  // 键盘：回车 / → 下一个，← 上一个，空格再听
  useEffect(() => {
    if (!word) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.repeat || e.metaKey || e.ctrlKey || e.altKey) return;
      if (e.target instanceof Element && e.target.closest('input, textarea, [role="dialog"], [role="alertdialog"]')) return;
      if (e.key === 'Enter' || e.key === 'ArrowRight') {
        e.preventDefault();
        go(1);
      } else if (e.key === 'ArrowLeft') {
        e.preventDefault();
        go(-1);
      } else if (e.key === ' ') {
        e.preventDefault();
        void read(word.word);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });

  const total = queue?.length ?? 0;
  const frame = (content: React.ReactNode, wide = false) => (
    <div className="flex h-svh flex-col overflow-hidden bg-background">
      <header className="flex h-14 shrink-0 items-center gap-4 border-b px-4 select-none">
        <Button variant="ghost" size="icon" aria-label="结束听写" title="结束听写" onClick={() => (word ? (stopReading(), setFinished(true)) : backToBook())}>
          <X />
        </Button>
        <span className="truncate text-sm font-medium">听写{title ? ` · ${title}` : ''}</span>
        {word && (
          <div className="mx-auto flex max-w-lg flex-1 items-center gap-3">
            <Progress value={(index / total) * 100} className="h-2 flex-1 [&>[data-slot=progress-indicator]]:bg-brand" />
            <span className="text-sm tabular-nums">
              {index + 1} / {total}
            </span>
          </div>
        )}
      </header>
      <main className="min-h-0 flex-1 overflow-y-auto">
        <div className={`mx-auto flex w-full flex-col gap-5 px-6 py-10 ${wide ? 'max-w-3xl' : 'max-w-xl'}`}>{content}</div>
      </main>
    </div>
  );

  if (error) {
    return frame(
      <div className="flex flex-col items-center gap-3 text-center">
        <TriangleAlert className="size-8 text-muted-foreground" />
        <p className="text-sm text-muted-foreground">{error}</p>
        <Button variant="outline" onClick={backToBook}>
          返回词汇本
        </Button>
      </div>
    );
  }
  if (!words) {
    return frame(
      <div className="flex items-center justify-center gap-2 text-muted-foreground" role="status">
        <Loader2 className="size-5 animate-spin" />
        正在准备…
      </div>
    );
  }

  // 开始前：顺序、间隔、要不要中文提示
  if (!queue) {
    return frame(
      <Card className="gap-5 p-6">
        <div className="space-y-1">
          <h2 className="text-lg font-semibold">听写 {words.length} 个词</h2>
          <p className="text-sm text-muted-foreground">准备好纸笔。每个词读 {REPEATS} 遍，写完点「下一个」，最后看答案核对。</p>
        </div>
        <div className="space-y-2">
          <Label>每遍之间</Label>
          <ToggleGroup type="single" value={String(gap)} onValueChange={(v) => v && setGap(Number(v))} className="w-fit rounded-lg bg-muted p-0.5" aria-label="每遍之间">
            {GAP_OPTIONS.map((o) => (
              <ToggleGroupItem key={o.seconds} value={String(o.seconds)} className="h-7 rounded-md px-3 data-[state=on]:bg-background data-[state=on]:shadow-sm">
                {o.label}
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
        </div>
        <Label className="flex items-center justify-between font-normal">
          打乱顺序
          <Switch checked={shuffle} onCheckedChange={setShuffle} aria-label="打乱顺序" />
        </Label>
        <Label className="flex items-center justify-between font-normal">
          显示中文意思
          <Switch checked={showMeaning} onCheckedChange={setShowMeaning} aria-label="显示中文意思" />
        </Label>
        <div className="flex gap-2">
          <Button onClick={start} disabled={words.length === 0}>
            开始听写
          </Button>
          <Button variant="outline" onClick={backToBook}>
            返回词汇本
          </Button>
        </div>
      </Card>
    );
  }

  // 听完：列出答案核对
  if (finished || !word) {
    const heard = queue.slice(0, finished ? Math.max(index + 1, 0) : total);
    return frame(
      <>
        <div className="flex items-center justify-between gap-3">
          <div className="space-y-1">
            <h2 className="text-lg font-semibold">答案</h2>
            <p className="text-sm text-muted-foreground">对照纸上写的，核对拼写。</p>
          </div>
          <div className="flex gap-2">
            <Button variant="outline" onClick={() => setQueue(null)}>
              再听写一遍
            </Button>
            <Button onClick={backToBook}>返回词汇本</Button>
          </div>
        </div>
        <Card className="gap-0 divide-y p-0">
          {heard.map((w, i) => (
            <div key={w.id} className="flex items-center gap-4 px-4 py-2.5">
              <span className="w-6 text-right text-sm text-muted-foreground tabular-nums">{i + 1}</span>
              <span className="min-w-0 flex-1">
                <span className="font-medium select-text">{w.word}</span>
                {w.ipa && <span className="ml-2 text-sm text-muted-foreground">{w.ipa}</span>}
              </span>
              <span className="max-w-[45%] truncate text-sm text-muted-foreground" title={w.meaning}>
                {w.meaning}
              </span>
              <SpeakButton variant="ghost" size="icon" label="播放发音" title="播放发音" {...audio.speak(w.word)} />
            </div>
          ))}
        </Card>
      </>,
      true
    );
  }

  return frame(
    <Card className="items-center gap-6 p-10">
      <Button
        variant="outline"
        size="icon"
        className="size-20 rounded-full [&_svg]:size-8"
        aria-label="再听一遍"
        title="再听一遍（空格）"
        onClick={() => void read(word.word)}
      >
        {audio.state.isLoading ? <Loader2 className="animate-spin" /> : <Volume2 />}
      </Button>
      <p className="h-5 text-sm text-muted-foreground tabular-nums">{round > 0 ? `第 ${round} / ${REPEATS} 遍` : '写好了点「下一个」'}</p>
      {showMeaning && <p className="text-center text-base select-text">{word.meaning}</p>}
      <div className="flex w-full items-center justify-between">
        <Button variant="ghost" onClick={() => go(-1)} disabled={index === 0}>
          <ArrowLeft />
          上一个
        </Button>
        <Button onClick={() => go(1)}>
          {index + 1 >= total ? '写完了，看答案' : '下一个'}
          <ArrowRight />
        </Button>
      </div>
    </Card>
  );
};
