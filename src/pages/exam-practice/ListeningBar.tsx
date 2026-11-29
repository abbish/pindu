import React, { useEffect, useMemo, useRef, useState } from 'react';
import { Headphones, Loader2, Pause, Play, RotateCcw, Volume2 } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { useClipTiming } from '@/hooks/useClipTimes';
import { useSentencePlayer, type ClipSource } from '@/hooks/useSentencePlayer';
import { passageService } from '@/services/passageService';
import { videoService } from '@/services/videoService';
import { cn } from '@/lib/utils';
import type { PaperPassage } from '@/types/exam';
import type { PassageVideo } from '@/types/video';

export interface ListeningBarProps {
  passage: PaperPassage;
  /** 最多播几遍；null 不限 */
  plays: number | null;
  /** 已经播了几遍（离开这一部分、退出再回来也接着算） */
  used: number;
  /** 点了播放（这一遍先记上） */
  onUse: () => void;
  /** 这一遍算数了：第一句播出来了，或第一句没播完就被停下 */
  onHeard: () => void;
  /** 这一遍没播出来（第一句就失败），退回一次 */
  onRefund: () => void;
  /** 时间到 / 正在交卷：停止播放，不能再播 */
  disabled?: boolean;
}

type Timed = { startMs?: number | null; endMs?: number | null };
const NO_TIMES: Timed[] = [];

/**
 * 场景片段的原声：短片地址 + 每句在短片里的起止（照短文练习的听力，useClipTiming 按声音校准）。
 * 不是片段、读不到短片或句子对不上时为 null，改用合成语音。
 */
function useClipVoiceSource(passage: PaperPassage): { source: ClipSource | null; loading: boolean } {
  const [loaded, setLoaded] = useState<{ id: number; clip: PassageVideo | null; times: Timed[] } | null>(null);
  useEffect(() => {
    if (!passage.isClip) return;
    let alive = true;
    void Promise.all([videoService.getPassageVideo(passage.id), passageService.getPassage(passage.id)]).then(([v, p]) => {
      if (!alive) return;
      const clip = v.success ? (v.data ?? null) : null;
      // 只取每句的起止；句子数和卷子上的对不上时不用原声（照不上句子）
      const times = p.success && p.data.sentences.length === passage.sentences.length ? p.data.sentences.map((s) => ({ startMs: s.startMs ?? null, endMs: s.endMs ?? null })) : null;
      setLoaded({ id: passage.id, clip: times ? clip : null, times: times ?? NO_TIMES });
    });
    return () => {
      alive = false;
    };
  }, [passage.id, passage.isClip, passage.sentences.length]);
  const current = loaded && loaded.id === passage.id ? loaded : null;
  const clip = current?.clip ?? null;
  const { sentences, ready } = useClipTiming(clip, current?.times ?? NO_TIMES, clip ? passage.id : null);
  const source = useMemo(() => (clip ? { url: clip.clipUrl, sentences, ready } : null), [clip, sentences, ready]);
  return { source, loading: passage.isClip && !current };
}

/**
 * 听力材料的播放条（不显示原文）：「播放」从头逐句播放，算一遍；场景片段播原声，其余用合成语音。
 * 不限次数时可以暂停、接着播；有次数上限时和真实考试一样一遍播到底，不能暂停（不然能反复重听同一句），
 * 显示「还能播 N 遍」，用完不能再播；第一句就没播出来的不算一遍。时间到了停止播放。
 */
export const ListeningBar: React.FC<ListeningBarProps> = ({ passage, plays, used, onUse, onHeard, onRefund, disabled = false }) => {
  // 这一遍还没播完（暂停后可以接着播）
  const [inPass, setInPass] = useState(false);
  /** 刚点了播放、第一句还没播完：播出来就告诉上面这一遍算数 */
  const awaitingFirst = useRef(false);
  const heard = () => {
    if (!awaitingFirst.current) return;
    awaitingFirst.current = false;
    onHeard();
  };
  const voice = useClipVoiceSource(passage);
  const player = useSentencePlayer(passage.sentences, {
    pauseMs: 400,
    onFinish: () => setInPass(false),
    clip: voice.source,
    afterSentence: (i) => {
      if (i === 0) heard();
    },
  });
  const limited = plays != null;
  const left = plays == null ? null : Math.max(0, plays - used);
  const total = passage.sentences.length;

  // 时间到：停下，这一遍结束
  const { stop } = player;
  useEffect(() => {
    if (!disabled) return;
    stop();
    setInPass(false);
  }, [disabled, stop]);

  const playFromStart = async () => {
    if (left === 0 || disabled) return;
    onUse();
    awaitingFirst.current = true;
    setInPass(true);
    const result = await player.play(0);
    // 第一句就没播出来（没配语音服务、网络不通）：这一遍不算，退回次数
    if (result.failedAt === 0) {
      awaitingFirst.current = false;
      onRefund();
      setInPass(false);
      return;
    }
    // 第一句没播完就停下了（时间到、离开）：也算这一遍
    heard();
  };

  const circle = 'size-10 rounded-full';
  let main: React.ReactNode;
  if (player.playing && limited) {
    // 限次数：播放中不能暂停，只显示在播
    main = (
      <span className={cn(circle, 'inline-flex shrink-0 items-center justify-center bg-primary text-primary-foreground')} role="status" aria-label="正在播放">
        {player.loading ? <Loader2 className="size-4 animate-spin" /> : <Volume2 className="size-4 animate-pulse" />}
      </span>
    );
  } else if (player.playing) {
    main = (
      <Button size="icon" className={circle} aria-label="暂停" onClick={player.stop}>
        {player.loading ? <Loader2 className="animate-spin" /> : <Pause />}
      </Button>
    );
  } else if (inPass) {
    // 不限次数时是暂停后接着播；限次数时只会是中途某一句没播出来，从那一句接着播
    main = (
      <Button size="icon" className={circle} aria-label="继续播放" disabled={disabled} onClick={() => void player.play(player.current ?? 0)}>
        <Play />
      </Button>
    );
  } else {
    main = (
      <Button size="icon" className={circle} aria-label="播放" disabled={disabled || left === 0 || total === 0 || voice.loading} onClick={() => void playFromStart()}>
        {voice.loading ? <Loader2 className="animate-spin" /> : <Play />}
      </Button>
    );
  }

  return (
    <div className="flex items-center gap-3 select-none">
      {main}
      <div className="min-w-0 flex-1 space-y-1">
        <div className="flex items-center gap-1.5 text-sm font-medium">
          <Headphones className="size-4 text-muted-foreground" />
          {inPass || player.playing ? `第 ${(player.current ?? 0) + 1} / ${total} 句` : '听力材料'}
        </div>
        <div className="flex gap-1" aria-hidden>
          {passage.sentences.map((_, i) => (
            <span key={i} className={cn('h-1.5 flex-1 rounded-full bg-border', inPass && player.current != null && i < player.current && 'bg-primary/40', inPass && i === player.current && 'bg-primary')} />
          ))}
        </div>
      </div>
      {left != null && <span className="shrink-0 text-sm text-muted-foreground tabular-nums">{left > 0 ? `还能播 ${left} 遍` : '播放次数已用完'}</span>}
      {inPass && !player.playing && !disabled && left !== 0 && (
        <Button variant="ghost" size="sm" onClick={() => void playFromStart()}>
          <RotateCcw />
          从头播放
        </Button>
      )}
    </div>
  );
};
