import React, { useState } from 'react';
import { Button } from '@/components/ui/button';
import { Progress } from '@/components/ui/progress';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import { SettingsRow, SettingsSection } from '@/components/SettingsLayout/SettingsLayout';
import { jobPercent } from '@/components/Jobs';
import { VoiceSelector, type TTSVoice } from '@/components/VoiceSelector';
import { useJobs } from '@/hooks/useJobs';
import type { LocalTtsStatus, LocalVoiceInfo } from '@/services/ttsService';
import { isJobActive } from '@/types/job';
import { formatBytes } from '@/utils/fileSize';

/** 本机朗读声音的下载任务 */
export const LOCAL_VOICE_JOB = 'local_tts_model';

/** 本机音色 → 音色卡片要的形状（与豆包音色同一个选择器） */
const asVoice = (v: LocalVoiceInfo, i: number): TTSVoice => ({
  id: i,
  providerId: 0,
  voiceId: v.id,
  voiceName: v.name,
  displayName: v.name,
  language: 'en',
  gender: v.gender,
  description: v.accent === 'us' ? '美音' : '英音',
  modelId: 'kokoro',
  isActive: true,
  isDefault: false,
  createdAt: '',
  updatedAt: '',
});

export interface LocalVoiceSectionProps {
  status: LocalTtsStatus;
  selectedVoiceId: string;
  onSelect: (voiceId: string) => void;
  onTest: (voiceId: string) => void;
  testingVoiceId?: string;
  playingVoiceId?: string;
  /** 打开「设置 → 本机模型」（没下载时去那里下载） */
  onOpenModels?: () => void;
}

/**
 * 「设置 → 朗读与发音」里本机声音的音色：没下载时一行「去下载」到「本机模型」（正在下载时显示进度），
 * 下载好后美音 / 英音的音色卡片，点了就用、可以试听（与豆包音色同一个选择器）。
 */
export const LocalVoiceSection: React.FC<LocalVoiceSectionProps> = ({ status, selectedVoiceId, onSelect, onTest, testingVoiceId, playingVoiceId, onOpenModels }) => {
  const jobs = useJobs();
  const [accent, setAccent] = useState<'all' | 'us' | 'gb'>('all');
  const downloading = jobs.find((j) => j.kind === LOCAL_VOICE_JOB && isJobActive(j));

  if (!status.ready) {
    return (
      <SettingsSection title="音色">
        <SettingsRow
          label="本机朗读声音"
          description={
            downloading ? (
              <span className="flex items-center gap-2">
                <Progress value={jobPercent(downloading)} className="h-1 w-40" aria-label="下载本机朗读声音进度" />
                {downloading.status === 'queued' ? '等待中' : `下载中 ${Math.floor(jobPercent(downloading))}%`}
              </span>
            ) : (
              `未下载 · ${formatBytes(status.totalBytes)}`
            )
          }
        >
          {!downloading && onOpenModels && (
            <Button variant="outline" size="sm" onClick={onOpenModels}>
              去下载
            </Button>
          )}
        </SettingsRow>
      </SettingsSection>
    );
  }

  return (
    <SettingsSection
      title="音色"
      actions={
        <ToggleGroup type="single" value={accent} onValueChange={(v) => v && setAccent(v as typeof accent)} className="rounded-lg bg-muted p-0.5" aria-label="按口音筛选">
          {(['all', 'us', 'gb'] as const).map((a) => (
            <ToggleGroupItem key={a} value={a} className="h-7 rounded-md px-3 text-sm data-[state=on]:bg-background data-[state=on]:shadow-sm">
              {a === 'all' ? '全部' : a === 'us' ? '美音' : '英音'}
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
      }
    >
      <div className="px-4 py-3">
        <VoiceSelector
          title=""
          voices={status.voices.filter((v) => accent === 'all' || v.accent === accent).map(asVoice)}
          selectedVoiceId={selectedVoiceId}
          onVoiceSelect={onSelect}
          onVoiceTest={onTest}
          testingVoiceId={testingVoiceId}
          playingVoiceId={playingVoiceId}
        />
      </div>
    </SettingsSection>
  );
};
