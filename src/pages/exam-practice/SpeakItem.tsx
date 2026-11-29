import React, { useEffect, useRef, useState } from 'react';
import { Loader2, Mic, RotateCcw, Square, Timer } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { InlineError } from '@/components/InlineError';
import { MicProblem } from '@/components/MicProblem';
import { useRecorder, type Take } from '@/hooks/useRecorder';
import { examService } from '@/services/examService';
import { recordingToPcmBase64 } from '@/utils/audioPcm';
import { formatDuration } from '@/utils/datetime';
import { cn } from '@/lib/utils';
import type { ItemResponse, PaperItem } from '@/types/exam';
import { ExamMarkdown } from './ExamMarkdown';
import { RecordingPlayer } from './RecordingPlayer';

type Phase = 'idle' | 'prep' | 'recording' | 'saving';

export interface SpeakItemProps {
  attemptId: number;
  item: PaperItem;
  mode: 'read_aloud' | 'respond';
  prepSec: number | null;
  speakSec: number;
  response: ItemResponse | undefined;
  /** 录音存好了（后端已把作答记成这段录音） */
  onSaved: (response: ItemResponse) => void;
  /** 这一部分时间到了 / 别的题在录音：不能开始 */
  disabled: boolean;
  /** 开始准备到录音存好期间为 true（同时只录一题，录音中不能交卷） */
  onBusyChange: (busy: boolean) => void;
}

/**
 * 口头作答：「开始」→ 准备 prepSec 秒（可以提前开始说）→ 录音，最长 speakSec 秒（可以提前停）→
 * 转成 16kHz 单声道 PCM 存进这次作答。朗读题显示要读的文字，回答题显示题目。录好的可以回放、重录。
 */
export const SpeakItem: React.FC<SpeakItemProps> = ({ attemptId, item, mode, prepSec, speakSec, response, onSaved, disabled, onBusyChange }) => {
  // 考试作答有停顿，不按静音自动停；到时间自动停
  const recorder = useRecorder({ silenceStopMs: 0, maxMs: speakSec * 1000 });
  const [phase, setPhase] = useState<Phase>('idle');
  const phaseRef = useRef<Phase>('idle');
  phaseRef.current = phase;
  const [prepLeft, setPrepLeft] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [localUrl, setLocalUrl] = useState<string | null>(null);
  const handledTake = useRef<Take | null>(null);
  const busyRef = useRef(onBusyChange);
  busyRef.current = onBusyChange;
  const savedRef = useRef(onSaved);
  savedRef.current = onSaved;

  const busy = phase !== 'idle';
  useEffect(() => {
    busyRef.current(busy);
  }, [busy]);
  // 离开（换部分、退出）时不再占着「录音中」
  useEffect(() => () => busyRef.current(false), []);

  /** 时间到 / 交卷把录音截停了：没录到声音时不提示「再录一次」 */
  const cutRef = useRef(false);
  const disabledRef = useRef(disabled);
  disabledRef.current = disabled;

  const record = async () => {
    // 准备时间刚好走完时已经停止作答：不再开始录
    if (disabledRef.current) {
      setPhase('idle');
      return;
    }
    cutRef.current = false;
    setPhase('recording');
    if (!(await recorder.start(String(item.id)))) setPhase((p) => (p === 'recording' ? 'idle' : p));
  };

  // 停止作答（时间到、正在交卷）：取消准备；正在录的截停，录到的照常存上（时间到的提示等它存好再弹出）
  const { stop: stopRecorder } = recorder;
  useEffect(() => {
    if (!disabled) return;
    const at = phaseRef.current;
    if (at === 'prep') setPhase('idle');
    else if (at === 'recording') {
      cutRef.current = true;
      stopRecorder();
    }
  }, [disabled, stopRecorder]);

  // 准备时间倒数，到 0 开始录
  useEffect(() => {
    if (phase !== 'prep') return;
    if (disabled) return;
    if (prepLeft <= 0) {
      void record();
      return;
    }
    const t = window.setTimeout(() => setPrepLeft((n) => n - 1), 1000);
    return () => window.clearTimeout(t);
    // record 每次渲染都是新函数，只跟着倒数走
  }, [phase, prepLeft, disabled]);

  // 一次录音结束：有录音就存，没录到（太短、麦克风打不开）回到开始前
  useEffect(() => {
    if (recorder.ended === 0 || phaseRef.current !== 'recording') return;
    const take = recorder.take;
    if (!take || take === handledTake.current) {
      setPhase('idle');
      if (!recorder.error && !cutRef.current) setError('没有录到声音，再录一次');
      return;
    }
    handledTake.current = take;
    recorder.close();
    setPhase('saving');
    void (async () => {
      let audio: string;
      try {
        audio = await recordingToPcmBase64(take.url);
      } catch {
        setError('录音读不出来，再录一次');
        setPhase('idle');
        return;
      }
      const r = await examService.saveRecording({ attemptId, itemId: item.id, audio });
      setPhase('idle');
      if (!r.success) {
        setError(`无法保存录音：${r.error}`);
        // 这次的录音地址已经换掉了上一段：回放时读已存的那段
        setLocalUrl(null);
        return;
      }
      setLocalUrl(take.url);
      savedRef.current({ prototype: 'speak', file: r.data, transcript: null });
    })();
    // 只在每次录音结束时处理
  }, [recorder.ended]);

  const start = () => {
    setError(null);
    if (prepSec && prepSec > 0) {
      setPrepLeft(prepSec);
      setPhase('prep');
    } else void record();
  };

  const content = item.content.prototype === 'speak' ? item.content : null;
  const hasRecording = response?.prototype === 'speak' && Boolean(response.file);
  const recordingLeft = Math.max(0, speakSec * 1000 - recorder.elapsedMs);

  return (
    <div className="flex flex-col gap-3">
      {content && <ExamMarkdown text={content.prompt} />}
      {mode === 'read_aloud' && content?.text && <p className="rounded-lg border bg-card px-5 py-4 text-lg leading-relaxed select-text">{content.text}</p>}

      <div className="flex flex-wrap items-center gap-3 rounded-lg border bg-muted/40 px-4 py-3 select-none">
        {phase === 'idle' && (
          <>
            <Button type="button" size="sm" variant={hasRecording ? 'outline' : 'default'} disabled={disabled} onClick={start}>
              {hasRecording ? <RotateCcw /> : <Mic />}
              {hasRecording ? '重新录' : '开始'}
            </Button>
            <span className="text-sm text-muted-foreground">
              {hasRecording ? '已录好' : [prepSec ? `准备 ${prepSec} 秒` : null, `最多说 ${formatDuration(speakSec * 1000)}`].filter(Boolean).join('，')}
            </span>
          </>
        )}
        {phase === 'prep' && (
          <>
            <span className="inline-flex items-center gap-1.5 font-medium tabular-nums" role="timer">
              <Timer className="size-4 text-muted-foreground" />
              准备 {prepLeft} 秒
            </span>
            <Button type="button" size="sm" disabled={disabled} onClick={() => void record()}>
              <Mic />
              开始说
            </Button>
          </>
        )}
        {phase === 'recording' && (
          <>
            <span className={cn('inline-flex items-center gap-1.5 font-medium tabular-nums', recorder.state === 'recording' && 'text-destructive')} role="timer">
              {recorder.state === 'recording' ? <span className="size-2.5 animate-pulse rounded-full bg-destructive" aria-hidden /> : <Loader2 className="size-4 animate-spin" />}
              {recorder.state === 'recording' ? `正在录音，还剩 ${formatDuration(recordingLeft, 'clock')}` : '正在打开麦克风…'}
            </span>
            {recorder.state === 'recording' && (
              <span className="flex h-5 items-end gap-0.5" aria-hidden>
                {recorder.live.slice(-24).map((v, i) => (
                  <span key={i} className="w-1 rounded-full bg-primary/70" style={{ height: `${Math.max(10, v * 100)}%` }} />
                ))}
              </span>
            )}
            <Button type="button" size="sm" variant="outline" onClick={recorder.stop}>
              <Square className="fill-current" />
              说完了
            </Button>
          </>
        )}
        {phase === 'saving' && (
          <span className="inline-flex items-center gap-1.5 text-sm text-muted-foreground" role="status">
            <Loader2 className="size-4 animate-spin" />
            正在保存录音…
          </span>
        )}
      </div>

      {hasRecording && phase === 'idle' && <RecordingPlayer key={response?.prototype === 'speak' ? (response.file ?? '') : ''} attemptId={attemptId} itemId={item.id} localUrl={localUrl} />}
      {recorder.error && phase === 'idle' && <MicProblem message={recorder.error} problem={recorder.problem} />}
      {error && <InlineError>{error}</InlineError>}
    </div>
  );
};
