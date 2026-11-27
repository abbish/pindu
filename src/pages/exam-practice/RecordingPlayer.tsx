import React, { useEffect, useState } from 'react';
import { Loader2, Play } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { useToast } from '@/components/Toast/ToastContainer';
import { loadRecordingUrl } from './recording';

export interface RecordingPlayerProps {
  attemptId: number;
  itemId: number;
  /** 刚录好的录音地址（还在本机内存里）：有就直接播，不用再读 */
  localUrl?: string | null;
}

/** 回放一道口头作答的录音：点「回放」时才读录音，读好后显示播放条 */
export const RecordingPlayer: React.FC<RecordingPlayerProps> = ({ attemptId, itemId, localUrl }) => {
  const toast = useToast();
  const [url, setUrl] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  // 自己读出来的地址离开时释放
  useEffect(() => () => {
    if (url) URL.revokeObjectURL(url);
  }, [url]);

  const src = localUrl ?? url;
  if (src) return <audio controls src={src} autoPlay={!localUrl} className="h-9 w-full max-w-md" />;
  const load = async () => {
    setLoading(true);
    const r = await loadRecordingUrl(attemptId, itemId);
    setLoading(false);
    if (r.success) setUrl(r.data);
    else toast.showError('无法播放录音', r.error);
  };
  return (
    <Button type="button" variant="outline" size="sm" className="self-start" disabled={loading} onClick={() => void load()}>
      {loading ? <Loader2 className="animate-spin" /> : <Play />}
      回放录音
    </Button>
  );
};
