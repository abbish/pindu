import { useCallback, useEffect, useState } from 'react';
import { useJob } from '@/hooks/useJobs';
import { dictationService } from '@/services/dictationService';
import type { DictationStatus } from '@/types/pronunciation';

/**
 * 语音输入模型（SenseVoice，本机识别）：通话前查是否已下载，没下载时引导下载。
 * `ready` null = 还在查；`supported` false = 这台电脑运行不了本机模型（只能打字）。
 */
export function useDictationModel() {
  const [status, setStatus] = useState<DictationStatus | null>(null);
  const [ready, setReady] = useState<boolean | null>(null);
  const [job, setJob] = useState<string | null>(null);
  const downloading = useJob(job);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    void dictationService.status().then((r) => {
      if (!r.success) {
        setReady(false);
        setError(r.error);
        return;
      }
      setStatus(r.data);
      setReady(r.data.ready);
      if (r.data.downloadJob) setJob(r.data.downloadJob);
    });
  }, []);

  useEffect(() => {
    if (downloading?.status === 'succeeded') {
      setReady(true);
      setJob(null);
    } else if (downloading?.status === 'failed') {
      setError('语音输入模型没有下载成功，请检查网络后再试');
      setJob(null);
    }
  }, [downloading?.status]);

  const download = useCallback(async () => {
    setError(null);
    const r = await dictationService.startDownload();
    if (r.success) setJob(r.data);
    else setError(r.error);
  }, []);

  /** 识别时发现模型不在了（被删掉） */
  const lost = useCallback(() => setReady(false), []);

  return { ready, supported: status?.supported ?? true, modelBytes: status?.modelBytes ?? 0, downloading, download, error, lost };
}
