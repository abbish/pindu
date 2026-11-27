import React, { useState } from 'react';
import { Headphones, Loader2, Pause, Play, RotateCcw } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { useSentencePlayer } from '@/hooks/useSentencePlayer';
import { cn } from '@/lib/utils';
import type { PaperPassage } from '@/types/exam';

export interface ListeningBarProps {
  passage: PaperPassage;
  /** 最多播几遍；null 不限 */
  plays: number | null;
  /** 已经播了几遍（离开这一部分再回来也接着算） */
  used: number;
  onUse: () => void;
  /** 这一遍没播出来（第一句就失败），退回一次 */
  onRefund: () => void;
}

/**
 * 听力材料的播放条（不显示原文）：「播放」从头逐句朗读，算一遍；中途暂停后「继续」接着这一遍，不另算；
 * 有次数上限时显示「还能播 N 遍」，用完不能再播；第一句就没播出来的不算一遍。
 */
export const ListeningBar: React.FC<ListeningBarProps> = ({ passage, plays, used, onUse, onRefund }) => {
  // 这一遍还没播完（暂停后可以接着播）
  const [inPass, setInPass] = useState(false);
  const player = useSentencePlayer(passage.sentences, { pauseMs: 400, onFinish: () => setInPass(false) });
  const left = plays == null ? null : Math.max(0, plays - used);
  const total = passage.sentences.length;

  const playFromStart = async () => {
    if (left === 0) return;
    onUse();
    setInPass(true);
    const result = await player.play(0);
    // 第一句就没播出来（没配语音服务、网络不通）：这一遍不算，退回次数
    if (result.failedAt === 0) {
      onRefund();
      setInPass(false);
    }
  };

  return (
    <div className="flex items-center gap-3 select-none">
      {player.playing ? (
        <Button size="icon" className="size-10 rounded-full" aria-label="暂停" onClick={player.stop}>
          {player.loading ? <Loader2 className="animate-spin" /> : <Pause />}
        </Button>
      ) : inPass ? (
        <Button size="icon" className="size-10 rounded-full" aria-label="继续播放" onClick={() => void player.play(player.current ?? 0)}>
          <Play />
        </Button>
      ) : (
        <Button size="icon" className="size-10 rounded-full" aria-label="播放" disabled={left === 0 || total === 0} onClick={() => void playFromStart()}>
          <Play />
        </Button>
      )}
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
      {inPass && !player.playing && left !== 0 && (
        <Button variant="ghost" size="sm" onClick={() => void playFromStart()}>
          <RotateCcw />
          从头播放
        </Button>
      )}
    </div>
  );
};
