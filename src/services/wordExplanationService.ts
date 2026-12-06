import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { BaseService } from './baseService';
import type { ApiResult, TutorReply, WordExplanation, WordTutorRequest } from '../types';
import type { SentenceRef } from '../types/passage';

/** 生成过程中的流式增量（后端事件 `word-explanation-delta`） */
export interface WordExplanationDelta {
  requestId: string;
  wordId: number;
  delta: string;
}

/**
 * 不在词汇本的目标词（单词卡）在讲解 / 答疑里用一个负数 id 代表（讲解与对话的缓存按 id 记），
 * 调用后端时换成 wordId 0 + cardWord。
 */
const cardWords = new Map<number, string>();
export function cardWordId(word: string): number {
  let hash = 0;
  for (const ch of word.toLowerCase()) hash = (hash * 31 + ch.charCodeAt(0)) | 0;
  const id = -(Math.abs(hash) + 1);
  cardWords.set(id, word);
  return id;
}
/** 围绕短文里一句话的对话：同样用负数 id（与单词卡的 id 范围错开），调用后端时换成 wordId 0 + sentence */
const sentenceRefs = new Map<number, SentenceRef>();
export function sentenceChatId(passageId: number, sentenceIndex: number): number {
  const id = -(2 ** 32 + passageId * 100_000 + sentenceIndex);
  sentenceRefs.set(id, { passageId, sentenceIndex });
  return id;
}
/** 围绕整篇短文 / 场景片段的对话：同样用负数 id（与单词卡、句子的 id 范围错开），调用后端时换成 wordId 0 + passageId */
const passageRefs = new Map<number, number>();
export function passageChatId(passageId: number): number {
  const id = -(2 ** 40 + passageId);
  passageRefs.set(id, passageId);
  return id;
}
/** 点评一次练习的对话：同样用负数 id（与上面的范围错开），调用后端时换成 wordId 0 + attemptId */
const attemptRefs = new Map<number, number>();
export function attemptChatId(attemptId: number): number {
  const id = -(2 ** 44 + attemptId);
  attemptRefs.set(id, attemptId);
  return id;
}
/** 点评计划某一天的全部练习（今天的学习总结，D80）：同样用负数 id，调用后端时换成 wordId 0 + planDay */
const dayRefs = new Map<number, { planId: number; date: string }>();
export function planDayChatId(planId: number, date: string): number {
  const id = -(2 ** 48 + planId * 1_000_000 + Number(date.replaceAll('-', '').slice(2)));
  dayRefs.set(id, { planId, date });
  return id;
}
/** 点评一次模拟考试：同样用负数 id，调用后端时换成 wordId 0 + examAttemptId */
const examRefs = new Map<number, number>();
export function examAttemptChatId(attemptId: number): number {
  const id = -(2 ** 46 + attemptId);
  examRefs.set(id, attemptId);
  return id;
}
/** 点评一次单词拼读练习：会话编号是字符串，按第一次出现的先后编一个负数 id（同一会话总是同一个），调用后端时换成 wordId 0 + sessionId */
const sessionRefs = new Map<number, string>();
const sessionIds = new Map<string, number>();
export function sessionChatId(sessionId: string): number {
  let id = sessionIds.get(sessionId);
  if (id === undefined) {
    id = -(2 ** 50 + sessionIds.size + 1);
    sessionIds.set(sessionId, id);
    sessionRefs.set(id, sessionId);
  }
  return id;
}
const target = (wordId: number) => {
  const planDay = dayRefs.get(wordId);
  if (planDay) return { wordId: 0, cardWord: null, planDay };
  const examAttemptId = examRefs.get(wordId);
  if (examAttemptId !== undefined) return { wordId: 0, cardWord: null, examAttemptId };
  const sessionId = sessionRefs.get(wordId);
  if (sessionId !== undefined) return { wordId: 0, cardWord: null, sessionId };
  const attemptId = attemptRefs.get(wordId);
  if (attemptId !== undefined) return { wordId: 0, cardWord: null, attemptId };
  const sentence = sentenceRefs.get(wordId);
  if (sentence) return { wordId: 0, cardWord: null, sentence };
  const passageId = passageRefs.get(wordId);
  if (passageId !== undefined) return { wordId: 0, cardWord: null, passageId };
  return wordId < 0 ? { wordId: 0, cardWord: cardWords.get(wordId) ?? null } : { wordId, cardWord: null };
};

/**
 * 单词讲解：由 agent 实时生成（Markdown，可流式显示，不落库）与 AI 老师答疑
 */
export class WordExplanationService extends BaseService {
  /** 生成讲解与推荐追问；`requestId` 用于在事件流里认出本次请求的增量 */
  async generateExplanation(
    wordId: number,
    requestId: string,
    modelId?: number
  ): Promise<ApiResult<WordExplanation>> {
    return this.executeWithLoading(() =>
      this.client.invoke<WordExplanation>('generate_word_explanation', { ...target(wordId), modelId, requestId })
    );
  }

  /** 订阅流式增量；返回取消订阅函数 */
  onDelta(handler: (delta: WordExplanationDelta) => void): Promise<UnlistenFn> {
    return listen<WordExplanationDelta>('word-explanation-delta', event => handler(event.payload));
  }

  /** 向 AI 老师提问，返回完整回答与推荐追问；回答过程中的增量见 onTutorDelta */
  async askTutor(request: WordTutorRequest): Promise<ApiResult<TutorReply>> {
    return this.executeWithLoading(() => this.client.invoke<TutorReply>('ask_word_tutor', { request: { ...request, ...target(request.wordId) } }));
  }

  /** 订阅 AI 老师回答的流式增量；返回取消订阅函数 */
  onTutorDelta(handler: (delta: WordExplanationDelta) => void): Promise<UnlistenFn> {
    return listen<WordExplanationDelta>('word-tutor-delta', event => handler(event.payload));
  }
}

export const wordExplanationService = new WordExplanationService();
