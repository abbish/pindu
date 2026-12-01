import { useCallback, useEffect, useRef, useState } from 'react';
import type { useAudioPlayer } from '@/hooks/useAudioPlayer';

/**
 * 通话里老师的话一句一句朗读：句子写完就排进来（`push`），按顺序读，读这一句时先生成下一句的语音。
 * 老师说话时麦克风听到声音，老师照常说（音量不变），等这段话识别出来、确认是学生真的开口了才 `stop`。
 * `speaking` 从第一句排进来到最后一句读完（含生成语音的等待）；`sounding` 是真的在出声。
 */
export function useSpeechQueue(audio: ReturnType<typeof useAudioPlayer>) {
  const queue = useRef<string[]>([]);
  const busy = useRef(false);
  const generation = useRef(0);
  /** 这一代的朗读：停下时连正在生成语音的那句一起取消（本机声音生成一句要一两秒，不取消会在停下之后才读出来） */
  const abort = useRef(new AbortController());
  /** 这一轮读过 / 要读的句子（回声判断用） */
  const said = useRef<string[]>([]);
  const [speaking, setSpeaking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const audioRef = useRef(audio);
  audioRef.current = audio;

  const pump = useCallback(async () => {
    if (busy.current) return;
    busy.current = true;
    setSpeaking(true);
    const mine = generation.current;
    const signal = abort.current.signal;
    while (queue.current.length > 0 && mine === generation.current) {
      const sentence = queue.current.shift()!;
      const next = queue.current[0];
      if (next) audioRef.current.prefetch(next, 'sentence');
      try {
        await audioRef.current.playSentence(sentence, undefined, { quiet: true, signal });
      } catch (e) {
        // 朗读不了（语音服务没配好、网络）：字幕照常显示；页面每次通话只提示一次
        setError(e instanceof Error ? e.message : String(e));
      }
    }
    if (mine === generation.current) {
      busy.current = false;
      setSpeaking(false);
    }
  }, []);

  const push = useCallback(
    (sentences: string[]) => {
      if (sentences.length === 0) return;
      queue.current.push(...sentences);
      said.current.push(...sentences);
      if (busy.current) audioRef.current.prefetch(sentences[0], 'sentence');
      void pump();
    },
    [pump]
  );


  /** 停下并清空（学生打断、结束通话） */
  const stop = useCallback(() => {
    generation.current += 1;
    abort.current.abort();
    abort.current = new AbortController();
    queue.current = [];
    busy.current = false;
    setSpeaking(false);
    audioRef.current.stop();
    audioRef.current.setVolume(1);
  }, []);

  /** 新的一轮开始：清掉上一轮读过的句子 */
  const newTurn = useCallback(() => {
    said.current = [];
  }, []);

  const spokenText = useCallback(() => said.current.join(' '), []);

  useEffect(() => () => stop(), [stop]);

  return {
    push,
    stop,
    newTurn,
    spokenText,
    speaking,
    sounding: speaking && audio.state.isPlaying,
    error,
    clearError: () => setError(null),
  };
}
