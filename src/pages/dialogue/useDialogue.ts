/**
 * 对话练习（通话）的数据：一次练习的记录 + 对话内容（按 pi 事件重建，与 AI 老师对话同一套转换）。
 * AI 老师的话经 `dialogue-event` 推送（按 dialogueId 区分）；练习工具的结果带着更新后的记录（词卡、卡片、小结跟着变）。
 */
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { useToast } from '@/components';
import { dialogueService } from '@/services/dialogueService';
import type { DialogueEventPayload, DialogueSession, StartDialogueRequest } from '@/types/dialogue';
import type { PiEvent } from '@/types/tutor';
import { applyEvent, dropAsk, emptyTranscript, openedTranscript, toAsk, type SeqEvent, type TranscriptState, type TutorAsk } from '@/utils/tutorTranscript';
import { dialogueTurns, latestRecord } from '@/utils/dialogueTranscript';

export function useDialogue() {
  const toast = useToast();
  const [record, setRecord] = useState<DialogueSession | null>(null);
  const [transcript, setTranscript] = useState<TranscriptState>(emptyTranscript());
  const [opening, setOpening] = useState(false);
  /** 收到过几次「老师开始回答」（agent_start）：按它判断某个请求对应的那一轮开始了没有（被停的那一轮迟到的结束不算） */
  const [starts, setStarts] = useState(0);
  const activeRef = useRef<string | null>(null);
  /** 打开时的快照序号：不大于它的事件已经算在快照里 */
  const seqFloor = useRef(0);
  /** 还没拿到 id（正在开始）或正在打开时：事件先存着 */
  const buffer = useRef<{ holding: boolean; events: Map<string, SeqEvent[]> }>({ holding: false, events: new Map() });

  // 事件按帧合并处理（流式增量很密）
  const pending = useRef<{ id: string; event: PiEvent }[]>([]);
  const frame = useRef(0);
  const enqueue = useCallback((id: string, event: PiEvent) => {
    pending.current.push({ id, event });
    if (frame.current) return;
    frame.current = requestAnimationFrame(() => {
      frame.current = 0;
      const events = pending.current.filter((p) => p.id === activeRef.current).map((p) => p.event);
      pending.current = [];
      if (events.length > 0) setTranscript((s) => events.reduce(applyEvent, s));
      const started = events.filter((e) => e.type === 'agent_start').length;
      if (started > 0) setStarts((n) => n + started);
    });
  }, []);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let disposed = false;
    void listen<DialogueEventPayload>('dialogue-event', ({ payload }) => {
      const { dialogueId, seq, event } = payload;
      if (event.type === 'extension_ui_request' && 'method' in event && event.method === 'notify' && dialogueId === activeRef.current) {
        const { message, notifyType } = event as { message?: string; notifyType?: string };
        if (message) (notifyType === 'error' ? toast.showError : toast.showWarning)(message);
      }
      const b = buffer.current;
      if (b.holding) {
        b.events.set(dialogueId, [...(b.events.get(dialogueId) ?? []), { seq, event }]);
        return;
      }
      if (dialogueId === activeRef.current && seq > seqFloor.current) enqueue(dialogueId, event);
    }).then((fn) => (disposed ? fn() : (unlisten = fn)));
    return () => {
      disposed = true;
      unlisten?.();
      cancelAnimationFrame(frame.current);
    };
  }, [enqueue, toast]);

  const release = (id: string): SeqEvent[] => {
    const events = buffer.current.events.get(id) ?? [];
    buffer.current = { holding: false, events: new Map() };
    return events;
  };

  /** 开始一次新练习（接通）；失败时返回原因，由页面显示 */
  const start = useCallback(
    async (request: StartDialogueRequest): Promise<{ ok: true } | { ok: false; error: string }> => {
      setOpening(true);
      buffer.current = { holding: true, events: new Map() };
      const result = await dialogueService.start(request);
      setOpening(false);
      if (!result.success) {
        buffer.current = { holding: false, events: new Map() };
        return { ok: false, error: result.error };
      }
      activeRef.current = result.data.id;
      seqFloor.current = 0;
      setRecord(result.data);
      // 开场已经在路上：先显示「老师在想」，期间收到的事件补上
      const later = release(result.data.id);
      setTranscript(later.reduce<TranscriptState>((s, e) => applyEvent(s, e.event), { ...emptyTranscript(), running: true }));
      return { ok: true };
    },
    []
  );

  /** 打开一次已有的练习（接着练或回看） */
  const open = useCallback(
    async (id: string): Promise<boolean> => {
      activeRef.current = id;
      setOpening(true);
      buffer.current = { holding: true, events: new Map() };
      const result = await dialogueService.open(id);
      setOpening(false);
      if (activeRef.current !== id) return false;
      if (!result.success) {
        buffer.current = { holding: false, events: new Map() };
        activeRef.current = null;
        toast.showError('无法打开这次练习', result.error);
        return false;
      }
      const asks = result.data.pendingAsks.map((raw) => toAsk(raw)).filter((a): a is TutorAsk => a !== null);
      seqFloor.current = result.data.seq;
      setRecord(result.data.session);
      setTranscript(openedTranscript(result.data, asks, release(id)));
      return true;
    },
    [toast]
  );

  /** 学生说一句；成功返回 true（输入框清空） */
  const send = useCallback(
    async (text: string): Promise<boolean> => {
      const id = activeRef.current;
      const message = text.trim();
      if (!id || !message) return false;
      setTranscript((s) => (s.running ? s : { ...s, running: true, pendingUser: { text: message, images: [], files: [] } }));
      const result = await dialogueService.send({ dialogueId: id, message });
      if (!result.success) {
        setTranscript((s) => ({ ...s, running: false, pendingUser: null }));
        toast.showError('无法发出这句话', result.error);
        return false;
      }
      setRecord((r) => (r && r.updatedAt > result.data.updatedAt ? r : result.data));
      return true;
    },
    [toast]
  );

  /** 「提示」、结束后「总结一下」：发给老师一句固定的请求；发出去返回 true */
  const act = useCallback(
    async (action: 'hint' | 'finish'): Promise<boolean> => {
      const id = activeRef.current;
      if (!id) return false;
      setTranscript((s) => (s.running ? s : { ...s, running: true }));
      const result = await dialogueService.send({ dialogueId: id, action });
      if (!result.success) {
        setTranscript((s) => ({ ...s, running: false }));
        toast.showError(action === 'finish' ? '无法请 AI 老师总结' : '无法请 AI 老师提示', result.error);
        return false;
      }
      return true;
    },
    [toast]
  );

  const stop = useCallback(async () => {
    const id = activeRef.current;
    if (!id) return;
    const result = await dialogueService.stop(id);
    if (!result.success) toast.showError('无法停下 AI 老师', result.error);
  }, [toast]);

  const answer = useCallback(
    async (reply: { value?: string; cancelled?: boolean }) => {
      const id = activeRef.current;
      const ask = transcript.asks[0];
      if (!id || !ask) return;
      setTranscript((s) => dropAsk(s, ask.id));
      const result = await dialogueService.answer({ dialogueId: id, requestId: ask.id, ...reply });
      if (!result.success) toast.showError('无法交回跟读结果', result.error);
    },
    [transcript.asks, toast]
  );

  const expireAsk = useCallback((askId: string) => setTranscript((s) => dropAsk(s, askId)), []);

  /** 回到开始前（「再练一次」） */
  const reset = useCallback(() => {
    activeRef.current = null;
    seqFloor.current = 0;
    setRecord(null);
    setTranscript(emptyTranscript());
  }, []);

  // 练习工具的结果带着更新后的记录
  const current = useMemo(() => latestRecord(transcript, record), [transcript, record]);
  const turns = useMemo(() => dialogueTurns(transcript), [transcript]);

  return { record: current, transcript, turns, starts, opening, start, open, send, act, stop, answer, expireAsk, reset, setRecord };
}
