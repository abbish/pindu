import { BaseService } from './baseService';
import type { ApiResult } from '../types';
import type {
  DialogueKind,
  DialogueOpened,
  DialoguePreparation,
  DialogueSendRequest,
  DialogueSession,
  DialogueUiAnswer,
  StartDialogueRequest,
} from '../types/dialogue';

/** 对话练习（handlers/dialogue.rs）：AI 老师的话经 `dialogue-event` 事件推送 */
export class DialogueService extends BaseService {
  /** 开始前的准备：候选词、默认挑的词、最近的练习 */
  async prepare(kind: DialogueKind, refId: number): Promise<ApiResult<DialoguePreparation>> {
    return this.executeWithLoading(() => this.client.invoke<DialoguePreparation>('get_dialogue_preparation', { kind, refId }));
  }

  /** 开始一次练习，返回练习记录；AI 老师的开场经事件推送 */
  async start(request: StartDialogueRequest): Promise<ApiResult<DialogueSession>> {
    return this.executeWithLoading(() => this.client.invoke<DialogueSession>('start_dialogue', { request }));
  }

  async open(dialogueId: string): Promise<ApiResult<DialogueOpened>> {
    return this.executeWithLoading(() => this.client.invoke<DialogueOpened>('open_dialogue', { dialogueId }));
  }

  /** 学生说一句（或点「提示」、结束后「总结一下」），返回更新后的练习记录 */
  async send(request: DialogueSendRequest): Promise<ApiResult<DialogueSession>> {
    return this.executeWithLoading(() => this.client.invoke<DialogueSession>('send_dialogue_message', { request }));
  }

  /** 记一段有效时长（毫秒，每次最多 5 分钟），计入学习时长 */
  async addTime(dialogueId: string, activeMs: number): Promise<ApiResult<void>> {
    return this.executeWithLoading(() => this.client.invoke<void>('add_dialogue_time', { dialogueId, activeMs }));
  }

  /** 停止 AI 老师正在说的话 */
  async stop(dialogueId: string): Promise<ApiResult<string[]>> {
    return this.executeWithLoading(() => this.client.invoke<string[]>('stop_dialogue', { dialogueId }));
  }

  /** 结束通话：停下 AI 老师，练习标为已结束（没有小结），返回练习记录 */
  async end(dialogueId: string): Promise<ApiResult<DialogueSession>> {
    return this.executeWithLoading(() => this.client.invoke<DialogueSession>('end_dialogue', { dialogueId }));
  }

  /** 离开练习页面：关掉这次练习的 AI 进程（AI 正在回答时后端不打断它） */
  async close(dialogueId: string): Promise<ApiResult<void>> {
    return this.executeWithLoading(() => this.client.invoke<void>('close_dialogue', { dialogueId }));
  }

  /** 一份素材的对话练习记录（新的在前） */
  async history(kind: DialogueKind, refId: number): Promise<ApiResult<DialogueSession[]>> {
    return this.executeWithLoading(() => this.client.invoke<DialogueSession[]>('get_dialogues', { kind, refId }));
  }

  /** 回答 AI 老师的提问（请学生读一句） */
  async answer(answer: DialogueUiAnswer): Promise<ApiResult<void>> {
    return this.executeWithLoading(() => this.client.invoke<void>('answer_dialogue_question', { answer }));
  }
}

export const dialogueService = new DialogueService();
