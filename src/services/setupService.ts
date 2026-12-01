import { BaseService } from './baseService';
import type { ApiResult } from '../types';
import type { ConnectAiRequest, ConnectAiResult, ConnectSpeechRequest, SetupRecord, SetupStatus, UpdateSetupRecordRequest } from '../types/setup';

/** 首次使用设置向导：现状、向导记录、一键连接 AI 服务 */
class SetupService extends BaseService {
  async getStatus(): Promise<ApiResult<SetupStatus>> {
    return this.executeWithLoading(async () => this.client.invoke<SetupStatus>('get_setup_status'));
  }

  async updateRecord(request: UpdateSetupRecordRequest): Promise<ApiResult<SetupRecord>> {
    return this.executeWithLoading(async () => this.client.invoke<SetupRecord>('update_setup_record', { request }));
  }

  /** 存密钥、挑模型、真实问一句、设为默认；失败时 data.ok = false，原因在 data.failure */
  async connectAi(request: ConnectAiRequest): Promise<ApiResult<ConnectAiResult>> {
    return this.executeWithLoading(async () => this.client.invoke<ConnectAiResult>('connect_ai_service', { request }));
  }

  /** 连接豆包语音：保存并真实读一个词；没通过时原来的密钥不变，返回原因 */
  async connectSpeech(request: ConnectSpeechRequest): Promise<ApiResult<void>> {
    return this.executeWithLoading(async () => this.client.invoke<void>('connect_speech_service', { request }));
  }
}

export const setupService = new SetupService();
