import { examService } from '@/services/examService';
import type { ApiResult } from '@/types';

/** base64 → 字节 */
export function base64ToBytes(base64: string): Uint8Array<ArrayBuffer> {
  const binary = atob(base64);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  return bytes;
}

/** 读一道口头作答的录音，返回可以播放的地址（用完调用方 revoke） */
export async function loadRecordingUrl(attemptId: number, itemId: number): Promise<ApiResult<string>> {
  const r = await examService.getRecording(attemptId, itemId);
  if (!r.success) return r;
  return { success: true, data: URL.createObjectURL(new Blob([base64ToBytes(r.data)], { type: 'audio/wav' })) };
}
