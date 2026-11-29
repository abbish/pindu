import { useCallback, useEffect, useRef, useState } from 'react';
import type { useAudioPlayer } from '@/hooks/useAudioPlayer';

/**
 * 通话里老师的话一句一句朗读：句子写完就排进来（`push`），按顺序读，读这一句时先生成下一句的语音。
 * `pause` / `resume` 给「学生好像开口了」用（打断时先停一停，确认是学生在说再 `stop`，是回声就接着读）。
 * `speaking` 从第一句排进来到最后一句读完（含生成语音的等待）；`sounding` 是真的在出声。
 */
export function useSpeechQueue(audio: ReturnType<typeof useAudioPlayer>) {
  const queue = useRef<string[]>([]);
  const busy = useRef(false);
  const generation = useRef(0);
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
    while (queue.current.length > 0 && mine === generation.current) {
      const sentence = queue.current.shift()!;
      const next = queue.current[0];
      if (next) audioRef.current.prefetch(next, 'sentence');
      try {
        await audioRef.current.playSentence(sentence, undefined, { quiet: true });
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
    queue.current = [];
    busy.current = false;
    setSpeaking(false);
    audioRef.current.stop();
  }, []);

  /** 新的一轮开始：清掉上一轮读过的句子 */
  const newTurn = useCallback(() => {
    said.current = [];
  }, []);

  const pause = useCallback(() => audioRef.current.pause(), []);
  const resume = useCallback(() => audioRef.current.resume(), []);
  const spokenText = useCallback(() => said.current.join(' '), []);

  useEffect(() => () => stop(), [stop]);

  return {
    push,
    stop,
    pause,
    resume,
    newTurn,
    spokenText,
    speaking,
    sounding: speaking && audio.state.isPlaying,
    error,
    clearError: () => setError(null),
  };
}
