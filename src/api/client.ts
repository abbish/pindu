import { invoke, type InvokeArgs } from '@tauri-apps/api/core';
import type { ApiResult } from '../types';
import { parseIpcError, toUserMessage } from './errors';

/** 开发模式下每次 invoke 派发的事件（DevTools 的 API 调用面板订阅它） */
export const API_CALL_EVENT = 'tauri-api-call';

/** 命令因为还没连 AI 服务失败时派发（App 级的引导弹窗订阅它） */
export const NEEDS_AI_EVENT = 'needs-ai-setup';

/** 刚弹过「需要先连接 AI 服务」的那句话：同一句的轻提示不再重复显示 */
let needsAiNotice: { text: string; at: number } | null = null;

/** 这句失败原因是不是刚由「需要先连接 AI 服务」弹窗说过了（几秒内） */
export function isNeedsAiNotice(text: string | undefined): boolean {
  return !!text && needsAiNotice?.text === text && Date.now() - needsAiNotice.at < 5000;
}

/** 改了「设置现状」（AI 服务、朗读、本机模型、学习者）的命令成功后派发（全局的设置现状缓存订阅它） */
export const SETUP_CHANGED_EVENT = 'setup-changed';

const SETUP_COMMANDS: ReadonlySet<string> = new Set([
  'create_ai_provider',
  'update_ai_provider',
  'delete_ai_provider',
  'set_default_ai_model',
  'create_ai_model',
  'update_ai_model',
  'delete_ai_model',
  'update_tts_config',
  'update_tts_preferences',
  'delete_local_tts_model',
  'delete_dictation_model',
  'delete_pronunciation_model',
  'update_prompt_profile',
  'apply_prompt_preset',
  'connect_ai_service',
  'connect_speech_service',
  'update_setup_record',
]);

/** 界面上有没有开着的弹窗 */
const dialogOpen = () =>
  typeof document !== 'undefined' && document.querySelector('[role="dialog"][data-state="open"], [role="alertdialog"][data-state="open"]') !== null;

/** 自动在后台调用的命令：没连 AI 时不弹引导（各自安静地降级） */
const QUIET_AI_COMMANDS: ReadonlySet<string> = new Set(['refresh_growth_note', 'start_word_cards']);

/** API_CALL_EVENT 的 detail */
export interface ApiCallEventDetail {
  command: string;
  args?: object;
}

/**
 * Tauri API 客户端：唯一直接调用 `invoke` 的地方。
 * 永远返回 `ApiResult<T>`，不抛异常；错误解析与面向用户的说法见 `./errors.ts`。
 */
export class TauriApiClient {
  async invoke<T>(command: string, args?: object): Promise<ApiResult<T>> {
    if (import.meta.env.DEV && typeof window !== 'undefined') {
      window.dispatchEvent(
        new CustomEvent<ApiCallEventDetail>(API_CALL_EVENT, { detail: { command, args } })
      );
    }
    try {
      const data = await invoke<T>(command, args as InvokeArgs | undefined);
      if (SETUP_COMMANDS.has(command) && typeof window !== 'undefined') {
        window.dispatchEvent(new CustomEvent(SETUP_CHANGED_EVENT));
      }
      return { success: true, data };
    } catch (error) {
      const { message, code } = parseIpcError(error);
      console.error(`[ipc] ${command} 失败:`, message);
      // 没有错误码 = 没进到命令里（命令未注册、参数对不上）：后端日志里没有记录，从这里补上
      if (code === undefined) this.log('ERROR', 'ipc', `${command} 调用失败`, message);
      // 已经开着弹窗时不再叠一层（也免得「去连接」丢掉弹窗里填的内容）：由那个弹窗就地显示原因
      if (code === 'AI_NOT_CONFIGURED' && !QUIET_AI_COMMANDS.has(command) && typeof window !== 'undefined' && !dialogOpen()) {
        needsAiNotice = { text: toUserMessage(message, code), at: Date.now() };
        window.dispatchEvent(new CustomEvent(NEEDS_AI_EVENT));
      }
      // error 是给用户看的一句话；原始信息留在 detail（DevTools / 日志排查用）
      return { success: false, error: toUserMessage(message, code), code, detail: message };
    }
  }

  /** 写一条应用日志（组件名在后端加 `UI:` 前缀）；写日志失败静默，不能再制造错误 */
  log(level: 'DEBUG' | 'INFO' | 'WARN' | 'ERROR', component: string, message: string, details?: string): void {
    invoke('write_client_log', { level, component, message, details: details ?? null }).catch(() => {});
  }
}

export const apiClient = new TauriApiClient();
