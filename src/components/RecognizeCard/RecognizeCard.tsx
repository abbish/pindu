import React, { useEffect } from 'react';
import { ChevronRight } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Card } from '@/components/ui/card';
import { SpeakButton } from '@/components/SpeakButton';
import type { SpeakStatus } from '@/hooks/useAudioPlayer';
import { OptionList } from '@/pages/passage-practice/OptionList';

export interface RecognizeCardProps {
  title: string;
  word: string;
  ipa?: string | null;
  /** 中文意思的选项（含正确的一个） */
  options: string[];
  answerIndex: number;
  /** 选了哪个；还没选为空 */
  chosen: number | null;
  onChoose: (index: number) => void;
  onContinue: () => void;
  onPlay: () => void;
  pronunciationStatus?: SpeakStatus;
  /** 选项下方、右侧的操作（「我已掌握」） */
  sideAction?: React.ReactNode;
  disabled?: boolean;
}

/**
 * 认读复习（D70，标准练法的早期复习）：看英文、听发音，从几个中文意思里选一个。几秒一个，选错显示正确的意思。
 * 1–4 选，回车继续。
 */
export const RecognizeCard: React.FC<RecognizeCardProps> = ({ title, word, ipa, options, answerIndex, chosen, onChoose, onContinue, onPlay, pronunciationStatus = 'idle', sideAction, disabled }) => {
  const locked = chosen !== null;
  useEffect(() => {
    if (disabled) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.repeat || e.isComposing || e.metaKey || e.ctrlKey || e.altKey) return;
      if (e.target instanceof Element && e.target.closest('input, textarea, [role="dialog"], [role="alertdialog"]')) return;
      if (!locked) {
        const i = '1234'.indexOf(e.key);
        if (i >= 0 && i < options.length) {
          e.preventDefault();
          onChoose(i);
        } else if (e.key === ' ') {
          e.preventDefault();
          onPlay();
        }
      } else if (e.key === 'Enter') {
        e.preventDefault();
        onContinue();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [locked, options.length, onChoose, onContinue, onPlay, disabled]);

  return (
    <Card className="gap-5 p-6">
      <h3 className="text-lg font-semibold">{title}</h3>
      <div className="flex flex-col items-center gap-2 py-4">
        <span className="text-4xl font-semibold tracking-wide select-text">{word}</span>
        {ipa && <span className="text-muted-foreground">{ipa}</span>}
        <SpeakButton variant="outline" status={pronunciationStatus} onClick={onPlay} label="播放发音" title="播放发音（空格）" text="播放发音" />
      </div>
      <p className="text-sm text-muted-foreground">选出它的中文意思</p>
      <OptionList options={options} value={chosen === null ? '' : String(chosen)} answer={String(answerIndex)} locked={locked} onChoose={(v) => onChoose(Number(v))} />
      {((locked && chosen !== answerIndex) || (!locked && sideAction)) && (
        <div className="flex justify-end">
          {locked ? (
            <Button onClick={onContinue}>
              下一题
              <ChevronRight />
            </Button>
          ) : (
            sideAction
          )}
        </div>
      )}
    </Card>
  );
};
