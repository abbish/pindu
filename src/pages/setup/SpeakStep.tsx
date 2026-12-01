import React, { useState } from 'react';
import { CircleCheck, Download, Loader2, Mic } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Skeleton } from '@/components/ui/skeleton';
import { InlineError } from '@/components/InlineError';
import { invalidatePronunciationCache } from '@/hooks/usePronunciation';
import { dictationService } from '@/services/dictationService';
import { pronunciationService } from '@/services/pronunciationService';
import { formatBytes } from '@/utils/fileSize';
import { SetupField, SetupFrame, type SetupFrameProps, type SetupPrimary } from './SetupFrame';

const MODELS = [
  { key: 'dictation', label: '语音输入', hint: '说话代替打字' },
  { key: 'pronunciation', label: '发音评估', hint: '跟读打分' },
] as const;

interface ModelState {
  supported: boolean;
  ready: boolean;
  modelBytes: number;
  downloadJob: string | null;
}

/** 两个本机模型的现状（进入向导时读好） */
export interface SpeakModels {
  dictation: ModelState;
  pronunciation: ModelState;
}

export interface SpeakStepProps extends Pick<SetupFrameProps, 'onBack' | 'backLabel' | 'hideSkip' | 'onLater'> {
  models: SpeakModels | null;
  loadError: string | null;
  /** 开始下载后刷新现状 */
  onStarted: () => void;
  onNext: () => void;
}

/**
 * 开口说：语音输入与发音评估两个本机模型。卡片里「下载（大小）」把两个一起交给后台任务并直接滑到下一屏，
 * 不用等下完（与「设置 → 本机模型」同一套下载）；不想下载点右边「跳过」。
 */
export const SpeakStep: React.FC<SpeakStepProps> = ({ models, loadError, onStarted, onNext, ...frame }) => {
  const [starting, setStarting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const list = models ? [models.dictation, models.pronunciation] : [];
  const missing = list.filter((m) => !m.ready && !m.downloadJob);
  const allReady = list.length > 0 && list.every((m) => m.ready);
  const supported = models?.dictation.supported ?? true;
  const bytes = missing.reduce((sum, m) => sum + m.modelBytes, 0);

  const download = async () => {
    if (!models || starting) return;
    setStarting(true);
    setError(null);
    const starts = [];
    if (!models.dictation.ready && !models.dictation.downloadJob) starts.push(dictationService.startDownload());
    if (!models.pronunciation.ready && !models.pronunciation.downloadJob) starts.push(pronunciationService.startDownload());
    const results = await Promise.all(starts);
    const failed = results.find((r) => !r.success);
    if (failed && !failed.success) {
      setStarting(false);
      setError(failed.error);
      // 另一个可能已经开始下载了：刷新现状，再点时不重复提交
      onStarted();
      return;
    }
    invalidatePronunciationCache();
    onStarted();
    // 保持转圈直到滑走
    onNext();
  };

  const primary: SetupPrimary =
    !models && !loadError
      ? { label: '继续', disabled: true }
      : supported && missing.length > 0
        ? { label: '跳过', onClick: onNext, busy: starting, skip: true }
        : { label: '继续', onClick: onNext };

  const stateText = (m: ModelState) => (m.ready ? '已下载' : m.downloadJob ? '正在下载' : formatBytes(m.modelBytes));

  return (
    <SetupFrame {...frame} icon={<Mic />} title="开口说" description="跟读打分、对话练习、对 AI 老师说话" primary={primary}>
      <SetupField label="本机语音模型">
        {loadError ? (
          <InlineError title="无法读取本机模型">{loadError}</InlineError>
        ) : !models ? (
          <Skeleton className="h-32 rounded-xl" />
        ) : (
          <div className="space-y-4 rounded-xl border bg-card p-5">
            <ul className="divide-y">
              {MODELS.map(({ key, label, hint }) => (
                <li key={key} className="flex items-center gap-3 py-2.5 first:pt-0 last:pb-0">
                  <span className="text-sm font-medium">{label}</span>
                  <span className="text-xs text-muted-foreground">{hint}</span>
                  <span className="ml-auto text-sm text-muted-foreground">{supported ? stateText(models[key]) : '—'}</span>
                </li>
              ))}
            </ul>
            {!supported ? (
              <p className="text-sm text-muted-foreground">这台电脑的系统版本太低，用不了</p>
            ) : allReady ? (
              <p className="flex items-center gap-2 text-sm font-medium">
                <CircleCheck className="size-4 text-primary" />
                已经可以用了
              </p>
            ) : missing.length === 0 ? (
              <p className="flex items-center gap-2 text-sm text-muted-foreground">
                <Loader2 className="size-4 animate-spin" />
                正在后台下载，可以先继续
              </p>
            ) : (
              <div className="flex justify-end">
                <Button variant="outline" onClick={() => void download()} disabled={starting}>
                  {starting ? <Loader2 className="animate-spin" /> : <Download />}
                  下载（{formatBytes(bytes)}）
                </Button>
              </div>
            )}
          </div>
        )}
      </SetupField>
      {error && <InlineError title="无法开始下载">{error}</InlineError>}
    </SetupFrame>
  );
};
