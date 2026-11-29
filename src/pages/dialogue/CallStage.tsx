import React, { useEffect, useState } from 'react';
import { GraduationCap } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { cn } from '@/lib/utils';
import type { DialogueUse } from '@/types/dialogue';
import { markUses, type CallLine } from '@/utils/callSpeech';

/** 老师现在的状态 */
export type CallStatus = 'connecting' | 'speaking' | 'listening' | 'thinking' | 'muted' | 'idle';

const STATUS_TEXT: Record<CallStatus, string> = {
  connecting: '正在接通…',
  speaking: '正在说',
  listening: '在听你说',
  thinking: '在想',
  muted: '已静音',
  idle: '',
};

/** 字幕留几行 */
const VISIBLE_LINES = 3;
const BARS = 7;

/** 声波：老师说话时自己起伏，在听时跟着学生的音量 */
const Wave: React.FC<{ status: CallStatus; level: number }> = ({ status, level }) => {
  const [tick, setTick] = useState(0);
  const moving = status === 'speaking' || status === 'thinking';
  useEffect(() => {
    if (!moving) return;
    const t = window.setInterval(() => setTick((n) => n + 1), status === 'speaking' ? 110 : 260);
    return () => window.clearInterval(t);
  }, [moving, status]);
  return (
    <div className="flex h-10 items-center gap-1.5" aria-hidden>
      {Array.from({ length: BARS }, (_, i) => {
        const middle = 1 - Math.abs(i - (BARS - 1) / 2) / BARS;
        let h = 0.12;
        if (status === 'speaking') h = 0.25 + 0.75 * middle * Math.abs(Math.sin(tick * 0.9 + i * 1.7));
        else if (status === 'thinking') h = 0.15 + 0.2 * Math.abs(Math.sin(tick * 0.6 + i));
        else if (status === 'listening') h = 0.12 + 0.88 * Math.min(1, level * 1.6) * middle;
        return (
          <span
            key={i}
            className={cn('w-1.5 rounded-full transition-[height] duration-100', status === 'listening' ? 'bg-success' : 'bg-primary')}
            style={{ height: `${Math.round(h * 100)}%` }}
          />
        );
      })}
    </div>
  );
};

/** 学生的一句：用到的目标词标出来（用对的绿色） */
const StudentText: React.FC<{ text: string; uses: DialogueUse[] }> = ({ text, uses }) => (
  <>
    {markUses(text, uses).map((p, i) =>
      p.use ? (
        <span
          key={i}
          className={cn(
            'rounded px-0.5 font-semibold',
            p.use === 'good' ? 'bg-success-soft text-success' : p.use === 'used' ? 'underline decoration-success/60 underline-offset-4' : 'text-warning'
          )}
        >
          {p.text}
        </span>
      ) : (
        <React.Fragment key={i}>{p.text}</React.Fragment>
      )
    )}
  </>
);

/**
 * 通话画面：中间是 AI 老师的头像、状态与声波；下面是字幕（最近几句，最新的一句最大，老师的话下面配中文）。
 * 请学生跟读时，字幕上方标出要读的那句；老师给了回答开头时列在字幕下面。
 */
export const CallStage: React.FC<{
  status: CallStatus;
  level: number;
  lines: CallLine[];
  uses: DialogueUse[];
  subtitles: boolean;
  /** 老师请学生读的那句 */
  reading: string | null;
  suggestions: string[];
  /** 不读这句（交回给老师「跳过了」） */
  onSkipReading: () => void;
  /** 一闪而过的提示（没听清、模型没下载等） */
  note: string | null;
}> = ({ status, level, lines, uses, subtitles, reading, onSkipReading, suggestions, note }) => {
  const recent = lines.filter((l) => (l.who === 'teacher' ? l.en : l.text)).slice(-VISIBLE_LINES);
  return (
    <div className="flex h-full flex-col items-center px-6">
      <div className="flex flex-1 flex-col items-center justify-center gap-4 pt-6">
        <div className="relative">
          {status === 'speaking' && <span className="absolute inset-0 animate-ping rounded-full bg-primary/20" />}
          <span
            className={cn(
              'relative flex size-32 items-center justify-center rounded-full bg-primary text-primary-foreground shadow-lg transition-shadow',
              status === 'listening' && 'ring-4 ring-success/50',
              status === 'muted' && 'opacity-60'
            )}
          >
            <GraduationCap className="size-14" />
          </span>
        </div>
        <div className="text-sm text-muted-foreground" aria-live="polite">
          {STATUS_TEXT[status]}
        </div>
        <Wave status={status} level={level} />
      </div>

      <div className="flex w-full max-w-3xl flex-col items-center gap-3 pb-6" aria-live="polite">
        {reading && (
          <div className="flex flex-col items-center gap-1 rounded-xl border border-primary/40 bg-primary/5 px-5 py-3 text-center">
            <span className="text-xs text-muted-foreground">跟读</span>
            <span className="select-text text-xl font-medium">{reading}</span>
            <Button variant="ghost" size="sm" className="mt-1 h-7 text-muted-foreground" onClick={onSkipReading}>
              跳过
            </Button>
          </div>
        )}
        {subtitles &&
          recent.map((line, i) => {
            const current = i === recent.length - 1;
            return (
              <div key={line.key} className={cn('flex flex-col items-center text-center transition-all', current ? 'gap-1' : 'opacity-50')}>
                {line.who === 'teacher' ? (
                  <>
                    <p className={cn('select-text', current ? 'text-2xl font-medium leading-snug' : 'text-base')}>{line.en}</p>
                    {line.zh && <p className={cn('select-text text-muted-foreground', current ? 'text-base' : 'text-sm')}>{line.zh}</p>}
                  </>
                ) : (
                  <p className={cn('select-text text-primary', current ? 'text-2xl leading-snug' : 'text-base')}>
                    <StudentText text={line.text} uses={line.index === null ? [] : uses.filter((u) => u.index === line.index)} />
                  </p>
                )}
              </div>
            );
          })}
        {suggestions.length > 0 && (
          <div className="flex flex-wrap items-center justify-center gap-2 text-sm">
            <span className="text-muted-foreground">可以这样说：</span>
            {suggestions.map((s) => (
              <span key={s} className="rounded-full border bg-muted/40 px-3 py-1 select-text">
                {s}
              </span>
            ))}
          </div>
        )}
        {note && <div className="text-sm text-muted-foreground">{note}</div>}
      </div>
    </div>
  );
};
