import React, { useMemo, useState } from 'react';
import { Mic, Send, SkipForward } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { SpeakButton } from '@/components/SpeakButton';
import { useSentenceSay } from '@/components/SayText/useSentenceSay';
import type { useAudioPlayer } from '@/hooks/useAudioPlayer';
import { readReply } from '@/utils/dialogueTranscript';

/**
 * AI 老师请学生读一句（ask_to_read）：先可以听一遍，再跟读，本机给发音评分（逐词标色）；读完把分数交回给老师，也可以跳过。
 * 评估没开或模型没下载时只录音，交回「没评分」。
 */
export const ReadAloudCard: React.FC<{
  sentence: string;
  hint?: string;
  audio: ReturnType<typeof useAudioPlayer>;
  onAnswer: (reply: { value?: string; cancelled?: boolean }) => void;
}> = ({ sentence, hint, audio, onAnswer }) => {
  const texts = useMemo(() => [sentence], [sentence]);
  const say = useSentenceSay(texts, undefined, () => audio.stop());
  const [sent, setSent] = useState(false);
  const speak = audio.speak(sentence, { kind: 'sentence' });
  const band = say.band(0);
  const result = say.resultOf(0);

  const submit = () => {
    setSent(true);
    say.stop();
    const unscored = band === 'recorded' ? '学生读了，这台电脑没有开发音评估，没有评分' : undefined;
    onAnswer({ value: readReply(result?.score ?? null, result?.words ?? [], unscored) });
  };

  return (
    <div className="flex flex-col gap-2 rounded-xl border border-primary/40 bg-primary/5 p-4">
      <div className="flex items-center gap-2 text-xs text-muted-foreground">
        <Mic className="size-3.5" />
        {hint || '读一读这句'}
      </div>
      <div className="group flex items-start gap-2">
        <div className="min-w-0 flex-1 select-text text-lg font-medium">{sentence}</div>
        <SpeakButton status={speak.status} onClick={speak.onClick} label="先听一遍" variant="ghost" size="icon" className="size-8" />
        {say.action(0)}
      </div>
      {say.below(0)}
      <div className="flex items-center justify-end gap-2">
        {!band && (
          <Button size="sm" variant="secondary" disabled={sent || say.recording} onClick={() => void say.run(0).then(() => say.release())}>
            <Mic />
            开始读
          </Button>
        )}
        <Button size="sm" variant="ghost" disabled={sent} onClick={() => onAnswer({ cancelled: true })}>
          <SkipForward />
          跳过
        </Button>
        <Button size="sm" disabled={sent || !band || say.recording} onClick={submit}>
          <Send />
          读好了
        </Button>
      </div>
    </div>
  );
};
