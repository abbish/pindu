import React, { useState } from 'react';
import { CircleCheck, Cloud, Download, Laptop, Loader2, Pause, Play, Volume2 } from 'lucide-react';
import { cn } from '@/lib/utils';
import { Button } from '@/components/ui/button';
import { Progress } from '@/components/ui/progress';
import { Skeleton } from '@/components/ui/skeleton';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import { InlineError } from '@/components/InlineError';
import { jobPercent } from '@/components/Jobs';
import { useAudioPlayer } from '@/hooks/useAudioPlayer';
import { useJobs } from '@/hooks/useJobs';
import { setupService } from '@/services/setupService';
import { ttsService, type LocalTtsStatus, type TtsEngine, type TtsPreferences } from '@/services/ttsService';
import { isJobActive } from '@/types/job';
import { formatBytes } from '@/utils/fileSize';
import { LOCAL_VOICE_JOB } from '../settings/LocalVoiceSection';
import { KeyConnectCard, keyPrimary, type KeyConnectResult } from './KeyConnectCard';
import { ChoiceContent, choiceCardClass, choiceGridClass, SetupField, SetupFrame, useAutoNext, type SetupFrameProps, type SetupPrimary } from './SetupFrame';

const VOLCENGINE_URL = 'https://console.volcengine.com/speech/new/';
const STEPS = ['注册火山引擎并完成实名认证', '开通「豆包语音」', '在「API Key 管理」里创建一个', '复制那一串字，回到这里粘贴'];
/** 口音 → 默认音色（更多音色在「设置 → 朗读与发音」） */
const ACCENTS = [
  { accent: 'us', label: '美音', voice: 'af_heart' },
  { accent: 'gb', label: '英音', voice: 'bf_emma' },
] as const;
const PREVIEW_TEXT = 'Hello! Nice to meet you. Let’s learn English together.';

/** 朗读这一屏要用的现状（进入向导时读好） */
export interface VoiceSetup {
  local: LocalTtsStatus;
  /** 豆包语音已连接 */
  cloud: boolean;
  prefs: TtsPreferences;
}

export interface SpeechStepProps extends Pick<SetupFrameProps, 'onBack' | 'backLabel' | 'hideSkip' | 'onLater'> {
  voice: VoiceSetup | null;
  loadError: string | null;
  /** 开始下载、连上豆包、改了口音以后刷新现状 */
  onChanged: () => void;
  onNext: () => void;
}

type Source = 'local' | 'cloud';

/**
 * 朗读声音：先选声音来源。本机声音（默认，免费）：选口音，卡片里「下载（大小）」交给后台任务并直接滑到下一屏，下好后可以试听；
 * 豆包语音：与连接 AI 服务同一张拿密钥的卡片，「连接」保存并真实读一个词验证，连上后自动滑到下一屏。
 * 用哪个来源按这里的动作记进朗读偏好（下载本机声音 → 本机，连上豆包 → 豆包），之后在「设置 → 朗读与发音」里改。
 */
export const SpeechStep: React.FC<SpeechStepProps> = ({ voice, loadError, onChanged, onNext, ...frame }) => {
  const supported = voice?.local.supported ?? true;
  // 没选过时按现状定（只设这一屏时现状可能晚一点才读到）：用不了本机声音、或连了豆包而本机声音没下载 → 豆包
  const [picked, setSource] = useState<Source | null>(null);
  const source: Source = picked ?? (!supported || (voice?.cloud && !voice.local.ready) ? 'cloud' : 'local');
  const [apiKey, setApiKey] = useState('');
  const [connecting, setConnecting] = useState(false);
  const [result, setResult] = useState<KeyConnectResult | null>(null);
  const [starting, setStarting] = useState(false);
  const [error, setError] = useState<{ title: string; message: string } | null>(null);
  const ok = Boolean(result?.ok);
  const locked = connecting || ok || starting;
  useAutoNext(ok, onNext);

  const audio = useAudioPlayer();
  const jobs = useJobs();
  const downloading = jobs.find((j) => j.kind === LOCAL_VOICE_JOB && isJobActive(j));

  /** 记下用哪个来源（失败只提示，不挡流程） */
  const saveEngine = async (engine: Exclude<TtsEngine, 'auto'>, extra: Partial<TtsPreferences> = {}) => {
    if (!voice) return true;
    const r = await ttsService.updatePreferences({ ...voice.prefs, ...extra, engine });
    if (!r.success) setError({ title: '无法保存朗读设置', message: r.error });
    return r.success;
  };

  const connect = async () => {
    if (!apiKey.trim() || locked) return;
    setConnecting(true);
    setResult(null);
    const r = await setupService.connectSpeech({ apiKey: apiKey.trim() });
    if (!r.success) {
      setConnecting(false);
      setResult({ error: { title: '无法连接豆包语音', message: r.error } });
      return;
    }
    await saveEngine('volcengine');
    setConnecting(false);
    onChanged();
    setResult({ ok: { text: '已连接豆包语音' } });
  };

  const download = async () => {
    if (!voice || locked) return;
    setStarting(true);
    setError(null);
    const r = await ttsService.startLocalDownload();
    if (!r.success) {
      setStarting(false);
      setError({ title: '无法开始下载', message: r.error });
      return;
    }
    await saveEngine('local');
    onChanged();
    // 保持转圈直到滑走
    onNext();
  };

  const accentOf = (id: string) => voice?.local.voices.find((v) => v.id === id)?.accent ?? 'us';
  const chooseAccent = async (accent: string) => {
    const choice = ACCENTS.find((a) => a.accent === accent);
    if (!voice || !choice || accentOf(voice.prefs.localVoice) === accent) return;
    audio.stop();
    const r = await ttsService.updatePreferences({ ...voice.prefs, localVoice: choice.voice });
    if (!r.success) return setError({ title: '无法保存朗读设置', message: r.error });
    onChanged();
  };

  const previewing = audio.state.isLoading || audio.state.isPlaying;
  const preview = () => {
    if (!voice) return;
    if (previewing) return audio.stop();
    void audio.playSentence(PREVIEW_TEXT, voice.prefs.localVoice).catch(() => undefined);
  };

  const localReady = Boolean(voice?.local.ready);
  const primary: SetupPrimary = !voice
    ? { label: '继续', disabled: !loadError, onClick: onNext }
    : source === 'cloud'
      ? keyPrimary({ connecting, ok, key: apiKey, ready: voice.cloud, onConnect: () => void connect(), onNext })
      : localReady || downloading
        ? { label: '继续', onClick: onNext }
        : { label: '跳过', onClick: onNext, busy: starting, skip: true };

  const localCard = voice && (
    <div className="space-y-4 rounded-xl border bg-card p-5">
      <div className="flex items-center gap-3">
        <span className="text-sm font-medium">口音</span>
        <ToggleGroup
          type="single"
          value={accentOf(voice.prefs.localVoice)}
          onValueChange={(v) => v && void chooseAccent(v)}
          disabled={locked}
          className="rounded-lg bg-muted p-0.5"
          aria-label="口音"
        >
          {ACCENTS.map((a) => (
            <ToggleGroupItem key={a.accent} value={a.accent} className="h-7 rounded-md px-3 text-sm data-[state=on]:bg-background data-[state=on]:shadow-sm">
              {a.label}
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
        <div className="ml-auto">
          {localReady ? (
            <Button variant="outline" onClick={preview}>
              {audio.state.isLoading ? <Loader2 className="animate-spin" /> : audio.state.isPlaying ? <Pause /> : <Play />}
              试听
            </Button>
          ) : downloading ? (
            <span className="text-sm text-muted-foreground">
              {downloading.status === 'queued' ? '等待中' : `下载中 ${Math.floor(jobPercent(downloading))}%`}
            </span>
          ) : (
            <Button variant="outline" onClick={() => void download()} disabled={locked}>
              {starting ? <Loader2 className="animate-spin" /> : <Download />}
              下载（{formatBytes(voice.local.totalBytes)}）
            </Button>
          )}
        </div>
      </div>
      {localReady ? (
        <p className="flex items-center gap-2 text-sm font-medium">
          <CircleCheck className="size-4 text-primary" />
          已经可以用了
        </p>
      ) : downloading ? (
        <div className="space-y-2">
          <Progress value={jobPercent(downloading)} className="h-1" aria-label="下载本机朗读声音进度" />
          <p className="text-sm text-muted-foreground">正在后台下载，可以先继续</p>
        </div>
      ) : null}
    </div>
  );

  return (
    <SetupFrame {...frame} icon={<Volume2 />} title="朗读声音" description="单词和句子读给你听" primary={primary}>
      {loadError ? (
        <InlineError title="无法读取朗读设置">{loadError}</InlineError>
      ) : !voice ? (
        <Skeleton className="h-60 rounded-xl" />
      ) : (
        <>
          <SetupField label="声音来源">
            <ToggleGroup
              type="single"
              spacing={3}
              value={source}
              onValueChange={(v) => {
                if (!v || locked) return;
                audio.stop();
                setSource(v as Source);
                setError(null);
              }}
              disabled={locked}
              className={cn(choiceGridClass, 'grid-cols-2')}
              aria-label="声音来源"
            >
              <ToggleGroupItem value="local" disabled={!supported || locked} className={cn(choiceCardClass, 'h-24 data-[state=on]:disabled:opacity-100')}>
                <ChoiceContent icon={Laptop} label="本机声音" hint={supported ? '免费，不用账号' : '这台电脑的系统版本太低，用不了'} />
              </ToggleGroupItem>
              <ToggleGroupItem value="cloud" className={cn(choiceCardClass, 'h-24 data-[state=on]:disabled:opacity-100')}>
                <ChoiceContent icon={Cloud} label="豆包语音" hint="音色更多，需要火山引擎账号" />
              </ToggleGroupItem>
            </ToggleGroup>
          </SetupField>
          <div key={source} className="animate-in fade-in slide-in-from-top-2 duration-200 motion-reduce:animate-none">
            {source === 'local' ? (
              localCard
            ) : (
              <KeyConnectCard
                steps={STEPS}
                url={VOLCENGINE_URL}
                connected={voice.cloud ? '已连接豆包语音' : null}
                value={apiKey}
                onChange={setApiKey}
                onSubmit={() => void connect()}
                locked={locked}
                result={result}
              />
            )}
          </div>
          {error && <InlineError title={error.title}>{error.message}</InlineError>}
        </>
      )}
    </SetupFrame>
  );
};
