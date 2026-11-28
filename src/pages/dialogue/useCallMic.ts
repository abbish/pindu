import { useEffect, useRef, useState } from 'react';
import { useRecorder, type Take } from '@/hooks/useRecorder';

/** 说完停顿多久算说完（毫秒，再按麦克风设置里的「等多久」放宽） */
const SILENCE_MS = 1300;
/** 一句最长录多久 */
const MAX_MS = 60_000;

/**
 * 通话的麦克风：`listen` 为真时一直听，学生说完（停顿）自动交出一段录音 `onTake`，处理完接着听；不用按键。
 * - 老师正在说时也在听（`speaking`）：听到声音先调 `onHeard`（页面先停一停朗读），录音交出时 `overlap` 为真，页面据此排除回声；
 * - `listen` 变假时：还没听到声音就停掉；已经在说的让他说完；
 * - `mute` 为真时立即停掉、丢掉这段。
 * 麦克风打不开时 `error` / `problem` 说明原因，`retry()` 再试。
 */
export function useCallMic({
  listen,
  mute,
  speaking,
  onHeard,
  onTake,
}: {
  listen: boolean;
  mute: boolean;
  speaking: boolean;
  onHeard: () => void;
  onTake: (take: Take, overlap: boolean) => Promise<void>;
}) {
  const recorder = useRecorder({ silenceStopMs: SILENCE_MS, maxMs: MAX_MS, voiceProcessing: true });
  const [failed, setFailed] = useState(false);
  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);
  const overlap = useRef(false);
  const discard = useRef(false);
  const handlers = useRef({ onHeard, onTake });
  handlers.current = { onHeard, onTake };
  const speakingRef = useRef(speaking);
  speakingRef.current = speaking;

  // 录完一段：交给页面（没听到说话的丢掉）
  const { take, heard, state } = recorder;
  useEffect(() => {
    if (!take) return;
    if (discard.current || !heard) {
      discard.current = false;
      return;
    }
    busyRef.current = true;
    setBusy(true);
    void handlers.current.onTake(take, overlap.current).finally(() => {
      busyRef.current = false;
      setBusy(false);
    });
  }, [take]);

  // 听到声音：老师正在说就先停一停
  useEffect(() => {
    if (!heard) return;
    if (speakingRef.current) {
      overlap.current = true;
      handlers.current.onHeard();
    }
  }, [heard]);

  // 该听的时候开始听
  useEffect(() => {
    if (!listen || mute || failed || busyRef.current || busy || state !== 'idle') return;
    overlap.current = false;
    discard.current = false;
    void recorder.start().then((ok) => {
      if (!ok) setFailed(true);
    });
  }, [listen, mute, failed, busy, state, recorder.ended]);

  // 不该听了：没开口的停掉；静音时连同正在说的一起丢掉
  useEffect(() => {
    if (state === 'idle') return;
    if (mute) {
      discard.current = true;
      recorder.stop();
    } else if (!listen && !heard) {
      discard.current = true;
      recorder.stop();
    }
  }, [listen, mute, state, heard]);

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
