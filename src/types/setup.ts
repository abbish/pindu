// 首次使用设置向导（与 src-tauri/src/types/setup.rs 一致，camelCase）

/** 向导与「完成设置」清单要知道的现状 */
export interface SetupStatus {
  ai: AiSetupState;
  /** 朗读服务能用 */
  speechReady: boolean;
  localModels: LocalModelsState;
  /** 设过学习者档案（没设过 = 按默认的小学生） */
  learnerSet: boolean;
  record: SetupRecord;
}

export interface AiSetupState {
  /** 有默认模型、启用着、密钥已填 */
  ready: boolean;
  providerName: string | null;
  modelName: string | null;
}

export interface LocalModelsState {
  /** 这台电脑能运行本机模型 */
  supported: boolean;
  /** 语音输入模型已下载 */
  dictation: boolean;
  /** 发音评估模型已下载 */
  pronunciation: boolean;
}

/** 向导记录 */
export interface SetupRecord {
  /** 向导结束的时刻（走完或点了「稍后设置」，UTC）；有了就不再自动打开 */
  completedAt: string | null;
  /** 点了「不再提示」的时刻（UTC） */
  dismissedAt: string | null;
  /** 跳过的步骤键 */
  skipped: string[];
}

/** 只改传了的：true 记下现在、false 清除；skipped 整体替换 */
export interface UpdateSetupRecordRequest {
  completed?: boolean;
  dismissed?: boolean;
  skipped?: string[];
}

/** 推荐的国内服务商（src-tauri/src/services/provider_presets.rs） */
export type ProviderPresetKey = 'deepseek' | 'kimi' | 'zhipu' | 'minimax';

/** 连接豆包语音：API Key */
export interface ConnectSpeechRequest {
  apiKey: string;
}

export interface ConnectAiRequest {
  preset: ProviderPresetKey;
  apiKey: string;
}

/** 连接失败的原因 */
export type FailureKind = 'auth' | 'balance' | 'rate_limit' | 'network' | 'unknown';

export interface ConnectFailure {
  kind: FailureKind;
  /** 给用户看的：发生了什么 + 下一步 */
  message: string;
  /** 服务商的原话（诊断用） */
  detail: string;
}

export interface ConnectedModel {
  id: number;
  displayName: string;
  modelId: string;
  supportsImages: boolean;
}

/** 一键连接的结果：失败也正常返回（ok = false + failure），原来的设置不变 */
export interface ConnectAiResult {
  ok: boolean;
  providerId: number | null;
  model: ConnectedModel | null;
  /** 测试时 AI 回的那句话 */
  greeting: string | null;
  failure: ConnectFailure | null;
}
