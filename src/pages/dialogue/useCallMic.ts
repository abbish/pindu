import { useEffect, useRef, useState } from 'react';
import { useRecorder, type Take } from '@/hooks/useRecorder';
import { TAIL_MS, type TakeTiming } from '@/utils/callSpeech';

/** 说完停顿多久算说完（毫秒，再按麦克风设置里的「等多久」放宽） */
const SILENCE_MS = 1100;
/** 一句最长录多久 */
const MAX_MS = 60_000;

/**
 * 通话的麦克风：`listen` 为真时一直听，学生说完（停顿）自动交出一段录音 `onTake`，处理完接着听；不用按键。
 * - 老师正在说时也在听（`speaking`）：听到声音先调 `onHeard`（页面把老师的声音调小，不停下），录音交出时 `timing` 是 speaking；
 *   老师刚说完 `TAIL_MS` 内听到的是 tail（余音、回声的尾巴，页面同样排除回声），
 *   页面据此判断是不是学生真的开口了（回声、附和不算）；这段最后没交出去（太短、静音时丢掉）时调 `onDropped`，页面恢复老师的音量；
 * - `listen` 变假时：还没听到声音就停掉；已经在说的让他说完；
 * - `active` 为假（不在通话中：挂断、看小结）或 `mute` 为真时关掉麦克风（正在录的丢掉，系统的录音指示随之熄灭）。
 * 麦克风打不开时 `error` / `problem` 说明原因，`retry()` 再试。
 */
export function useCallMic({
  active,
  listen,
  mute,
  speaking,
  onHeard,
  onDropped,
  onTake,
}: {
  active: boolean;
  listen: boolean;
  mute: boolean;
  speaking: boolean;
  onHeard: () => void;
  onDropped: () => void;
  /** `gapMs`：tail 时老师说完到听到声音隔了多久 */
  onTake: (take: Take, timing: TakeTiming, gapMs?: number) => Promise<void>;
}) {
  const recorder = useRecorder({ silenceStopMs: SILENCE_MS, maxMs: MAX_MS, voiceProcessing: true });
  const [failed, setFailed] = useState(false);
  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);
  /** 这段录音期间老师在说、听到了声音（老师的声音已经调小） */
  const overlap = useRef(false);
  /** 这段录音是老师刚说完时听到声音的 */
  const tail = useRef(false);
  /** tail：老师说完到听到声音隔了多久 */
  const tailGap = useRef<number | undefined>(undefined);
  /** 老师上次说完的时刻 */
  const spokeAt = useRef(0);
  /** 交出过的最后一段（同一段不交第二次） */
  const lastTake = useRef<Take | null>(null);
  /** 这段录音交给了页面 */
  const handed = useRef(false);
  const discard = useRef(false);
  const handlers = useRef({ onHeard, onDropped, onTake });
  handlers.current = { onHeard, onDropped, onTake };
  const speakingRef = useRef(speaking);
  speakingRef.current = speaking;
  useEffect(() => {
    if (!speaking) spokeAt.current = Date.now();
  }, [speaking]);
  const on = active && !mute;
  const onRef = useRef(on);
  onRef.current = on;

  // 录完一段：交给页面（没听到说话的丢掉）
  const { take, heard, state, ended } = recorder;
  useEffect(() => {
    if (!take || take === lastTake.current) return;
    lastTake.current = take;
    if (discard.current || !heard || !on) {
      discard.current = false;
      return;
    }
    handed.current = true;
    busyRef.current = true;
    setBusy(true);
    const timing = overlap.current ? 'speaking' : tail.current ? 'tail' : 'free';
    void handlers.current.onTake(take, timing, timing === 'tail' ? tailGap.current : undefined).finally(() => {
      busyRef.current = false;
      setBusy(false);
    });
  }, [take]);

  // 一段录音结束：老师说话时听到了声音、录音却没交出去（太短、静音、挂断）：恢复老师的音量
  useEffect(() => {
    if (ended === 0) return;
    if (overlap.current && !handed.current) handlers.current.onDropped();
    overlap.current = false;
    tail.current = false;
    handed.current = false;
  }, [ended]);

  // 听到声音：老师正在说就先把他的声音调小
  useEffect(() => {
    if (!heard) return;
    if (speakingRef.current) {
      overlap.current = true;
      handlers.current.onHeard();
    } else if (Date.now() - spokeAt.current < TAIL_MS) {
      // 老师刚说完：可能是余音、回声的尾巴（隔得久的是学生在回答，页面按间隔判断）
      tail.current = true;
      tailGap.current = Date.now() - spokeAt.current;
    }
  }, [heard]);

  // 该听的时候开始听
  useEffect(() => {
    if (!on || !listen || failed || busyRef.current || busy || state !== 'idle') return;
    overlap.current = false;
    tail.current = false;
    handed.current = false;
    discard.current = false;
    // 先打开麦克风：打不开才算失败（期间挂断、静音关掉的不算；开始前被停下的 start 也返回 false，不算）
    void recorder.open().then((ok) => {
      if (!ok) {
        if (onRef.current) setFailed(true);
        return;
      }
      if (onRef.current) void recorder.start();
    });
  }, [on, listen, failed, busy, state, ended]);

  // 不在通话中、静音：关掉麦克风（正在录的不交出）
  useEffect(() => {
    if (!on) recorder.close();
  }, [on]);

  // 不该听了：没开口的停掉
  useEffect(() => {
    if (state === 'idle' || !on) return;
    if (!listen && !heard) {
      discard.current = true;
      recorder.stop();
    }
  }, [listen, on, state, heard]);

  // 离开页面：关掉麦克风
  useEffect(() => () => recorder.close(), []);

  return {
    /** 正在听（录音中） */
    listening: state === 'recording',
    /** 听到学生在说 */
    hearing: state === 'recording' && heard,
    /** 正在识别 / 评分刚交出的那段 */
    busy,
    level: recorder.level,
    error: failed ? recorder.error : null,
    problem: recorder.problem,
    retry: () => setFailed(false),
  };
}
