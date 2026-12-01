import React, { useEffect, useRef, useState } from 'react';
import { CheckCircle2, CircleAlert, Loader2, Pencil } from 'lucide-react';
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Skeleton } from '@/components/ui/skeleton';
import { SettingsPanel, SettingsRow, SettingsSection } from '@/components/SettingsLayout/SettingsLayout';
import { useToast } from '@/components/Toast/ToastContainer';
import { PageError } from '@/components/PageError';
import { cn } from '@/lib/utils';
import { ttsService, type LocalTtsStatus, type TTSVoice, type TtsCacheStats, type TtsConfig, type TtsEngine, type TtsPreferences, type UpdateTtsConfigRequest } from '../../services/ttsService';
import { Label } from '@/components/ui/label';
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group';
import { useOnJobFinished } from '@/hooks/useJobs';
import { LOCAL_VOICE_JOB, LocalVoiceSection } from './LocalVoiceSection';
import { formatBytes } from '@/utils/fileSize';
import { TtsConfigModal } from './TtsConfigModal';
import { TtsStyleSection } from './TtsStyleSection';
import { VoiceSelector } from '@/components/VoiceSelector';
import { Input } from '@/components/ui/input';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';

/** 试听文本：短句（含数字），按句子朗读的风格读，贴近练习与短文的实际用法 */
const PREVIEW_TEXT = 'The elephant is a very large animal. It can eat 150 kilograms of food a day.';

/** 实际用的声音：偏好是 auto 时，连了豆包用豆包、没连用本机 */
export function effectiveEngine(prefs: Pick<TtsPreferences, 'engine'>, cloudConfigured: boolean): Exclude<TtsEngine, 'auto'> {
  if (prefs.engine === 'auto') return cloudConfigured ? 'volcengine' : 'local';
  return prefs.engine;
}

/**
 * 朗读的两部分设置（共用配置读取与试听播放器）：
 * - `service`：「服务与模型 → 语音服务」的豆包连接（只读设置行 + 编辑弹窗）与缓存清理，自带面板；
 * - `voice`：「学习偏好 → 朗读与发音」里的声音来源（本机 / 豆包）、音色与朗读风格，嵌在那一页里；
 *   选豆包但没连接时引导去语音服务，选本机但没下载时就地下载。朗读偏好整页只有这一份（风格那一节也用它）。
 */
export const TTSSettings: React.FC<{ part: 'service' | 'voice'; onOpenService?: () => void; onOpenModels?: () => void }> = ({ part, onOpenService, onOpenModels }) => {
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [config, setConfig] = useState<TtsConfig | null>(null);
  const [voices, setVoices] = useState<TTSVoice[]>([]);
  const [saving, setSaving] = useState(false);
  const [cacheLoading, setCacheLoading] = useState(false);
  const [cacheStats, setCacheStats] = useState<TtsCacheStats | null>(null);
  const [showEdit, setShowEdit] = useState(false);
  /** 音色筛选：全部 / 女声 / 男声 */
  const [gender, setGender] = useState<'all' | 'female' | 'male'>('all');
  /** 用其他音色 ID（不在预置列表里） */
  const [customVoice, setCustomVoice] = useState('');
  const [showCustomVoice, setShowCustomVoice] = useState(false);
  /** 朗读偏好（声音来源、本机音色、风格、音调、音量） */
  const [prefs, setPrefs] = useState<TtsPreferences | null>(null);
  /** 最近保存成功的偏好（保存失败时退回） */
  const savedPrefs = useRef<TtsPreferences | null>(null);
  /** 本机朗读声音的现状与音色 */
  const [local, setLocal] = useState<LocalTtsStatus | null>(null);

  // 确认对话框状态
  const [confirmDialog, setConfirmDialog] = useState<{
    isOpen: boolean;
    title: string;
    message: string;
    onConfirm: () => void;
    type?: 'danger' | 'warning' | 'info';
  }>({
    isOpen: false,
    title: '',
    message: '',
    onConfirm: () => {},
    type: 'warning'
  });

  const toast = useToast();

  useEffect(() => {
    loadData();
    loadCacheStats();
    if (part === 'voice') {
      void loadLocal();
      void ttsService.getPreferences().then((r) => {
        if (!r.success) return toast.showError('无法读取朗读设置', r.error);
        savedPrefs.current = r.data;
        setPrefs(r.data);
      });
    }
  }, []);

  const loadLocal = async () => {
    const r = await ttsService.localStatus();
    // 读不到时按这台电脑用不了本机声音处理（只剩豆包），不让整节一直停在加载
    setLocal(r.success ? r.data : { supported: false, ready: false, totalBytes: 0, downloadJob: null, voices: [] });
  };
  // 本机朗读声音下载完（或失败）后刷新
  useOnJobFinished((job) => {
    if (job.kind === LOCAL_VOICE_JOB && part === 'voice') void loadLocal();
  });

  /** 保存朗读偏好；失败时退回并提示 */
  const savePrefs = async (next: TtsPreferences) => {
    setPrefs(next);
    const r = await ttsService.updatePreferences(next);
    if (!r.success) {
      toast.showError('无法保存朗读设置', r.error);
      setPrefs(savedPrefs.current);
      return false;
    }
    savedPrefs.current = r.data;
    setPrefs(r.data);
    return true;
  };

  const loadCacheStats = async () => {
    const result = await ttsService.getCacheStats();
    if (result.success) setCacheStats(result.data);
  };

  /** silent：保存后的刷新不换成骨架屏（否则页面高度塌掉、滚动跳回顶部，子组件也会重新挂载） */
  const loadData = async (silent = false) => {
    if (!silent) setLoading(true);
    const [configResult, voicesResult] = await Promise.all([ttsService.getTtsConfig(), ttsService.getTTSVoices()]);
    if (configResult.success) setConfig(configResult.data);
    if (!silent) setLoadError(configResult.success ? null : configResult.error);
    if (voicesResult.success || !silent) setVoices(voicesResult.success ? voicesResult.data : []);
    setLoading(false);
  };

  /**
   * 试听：整页只有一个播放器。点新的试听先停掉正在播的；再点正在播的那个就停止。
   * key = 'style'（朗读风格的试听）或音色 ID
   */
  const audioRef = useRef<HTMLAudioElement | null>(null);
  const previewRun = useRef(0);
  const [preview, setPreview] = useState<{ key: string; state: 'loading' | 'playing' } | null>(null);
  const stopPreview = () => {
    previewRun.current += 1;
    audioRef.current?.pause();
    audioRef.current = null;
    setPreview(null);
  };
  useEffect(() => () => stopPreview(), []);
  const togglePreview = async (key: string, text: string, voiceId?: string) => {
    if (preview?.key === key) return stopPreview();
    stopPreview();
    const run = previewRun.current;
    setPreview({ key, state: 'loading' });
    // 和实际朗读一样逐句合成（短文、例句都是一句一请求），试听到的才是实际效果
    const sentences = text.split(/(?<=[.!?])\s+/).filter(Boolean);
    const results = await Promise.all(sentences.map((t) => ttsService.textToSpeech({ text: t, voiceId, style: 'sentence', useCache: false })));
    if (run !== previewRun.current) return;
    const failed = results.find((r) => !r.success);
    if (failed && !failed.success) {
      setPreview(null);
      return toast.showError('无法试听', failed.error);
    }
    const urls = results.flatMap((r) => (r.success ? [r.data.audioUrl] : []));
    setPreview({ key, state: 'playing' });
    const playAt = (i: number) => {
      if (run !== previewRun.current) return;
      if (i >= urls.length) return setPreview(null);
      const audio = new Audio(urls[i]);
      audioRef.current = audio;
      audio.onended = () => playAt(i + 1);
      audio.play().catch(() => {
        if (run !== previewRun.current) return;
        setPreview(null);
        toast.showError('无法播放试听', '音频没能开始播放，请再试一次');
      });
    };
    playAt(0);
  };

  const handleSave = async (request: UpdateTtsConfigRequest) => {
    if (Object.keys(request).length === 0) {
      setShowEdit(false);
      return;
    }
    setSaving(true);
    setSaveError(null);
    const result = await ttsService.updateTtsConfig(request);
    setSaving(false);
    if (!result.success) {
      setSaveError(result.error);
      return;
    }
    toast.showSuccess('已保存语音合成配置');
    setShowEdit(false);
    await loadData(true);
  };

  /** 直接在页面上改的设置（音色、语速）：立即保存 */
  const quickSave = async (request: UpdateTtsConfigRequest, done: string) => {
    const result = await ttsService.updateTtsConfig(request);
    if (!result.success) return toast.showError('无法保存', result.error);
    toast.showSuccess(done);
    await loadData(true);
  };
  const chooseVoice = (voiceId: string) => {
    if (!config || voiceId === config.defaultVoiceId) return;
    const name = voices.find((v) => v.voiceId === voiceId)?.displayName ?? voiceId;
    void quickSave({ defaultVoiceId: voiceId }, `已换成 ${name}`);
  };

  const handleVoiceTest = (voiceId: string) => void togglePreview(voiceId, PREVIEW_TEXT, voiceId);

  // 清理缓存：olderThanDays = 30 只清很久没用的；0 = 全部清空
  const handleClearTTSCache = (olderThanDays: number) => {
    const all = olderThanDays === 0;
    const size = formatBytes(all ? cacheStats?.totalBytes : cacheStats?.staleBytes);
    setConfirmDialog({
      isOpen: true,
      title: all ? '清空全部语音缓存？' : `清理 ${olderThanDays} 天没用过的语音缓存？`,
      message: all
        ? `删除全部 ${cacheStats?.entries ?? 0} 条缓存，共 ${size}。之后播放时重新生成，会消耗语音合成额度。`
        : `删除 ${cacheStats?.staleEntries ?? 0} 条缓存，共 ${size}。`,
      type: all ? 'danger' : 'warning',
      onConfirm: async () => {
        setConfirmDialog(prev => ({ ...prev, isOpen: false }));
        setCacheLoading(true);
        const result = await ttsService.clearTTSCache(olderThanDays);
        setCacheLoading(false);
        if (result.success) {
          toast.showSuccess(`已清理 ${result.data} 条语音缓存`);
        } else {
          toast.showError('无法清理语音缓存', result.error);
        }
        await loadCacheStats();
      },
    });
  };

  const title = '语音服务';

  if (loading || !config) {
    const body =
      !loading && loadError ? (
        <PageError title="无法加载语音合成配置" message={loadError} onRetry={() => loadData()} />
      ) : (
        <>
          <Skeleton className="h-48 rounded-xl" />
          <Skeleton className="h-20 rounded-xl" />
        </>
      );
    return part === 'service' ? <SettingsPanel title={title}>{body}</SettingsPanel> : body;
  }

  const authText = config.hasApiKey
    ? `API Key ${config.apiKeyPreview ?? ''}••••`
    : config.hasAccessKey
      ? `AppID ${config.appId || '未填写'} · Access Token ${config.accessKeyPreview ?? ''}••••`
      : '未设置';

  /** 豆包语音连接（鉴权、资源、音质）：不常改、含密钥，在弹窗里编辑 */
  const connection = (
    <SettingsSection
      title="豆包语音连接"
      actions={
        <Button variant={config.configured ? 'outline' : 'default'} size="sm" onClick={() => setShowEdit(true)} disabled={saving}>
          <Pencil />
          {config.configured ? '编辑…' : '设置连接'}
        </Button>
      }
    >
      <SettingsRow label="鉴权">
        <span className={cn('font-mono text-xs select-text', !config.hasApiKey && !config.hasAccessKey && 'text-warning')}>{authText}</span>
      </SettingsRow>
      <SettingsRow label="资源 ID">
        <span className="font-mono text-xs select-text">{config.resourceId ? config.effectiveResourceId : `自动 · ${config.effectiveResourceId}`}</span>
      </SettingsRow>
      <SettingsRow label="音质">
        <span className="text-sm tabular-nums">{config.sampleRate / 1000}kHz MP3</span>
      </SettingsRow>
    </SettingsSection>
  );

  if (part === 'voice') {
    if (!prefs || !local) {
      return <Skeleton className="h-48 rounded-xl" />;
    }
    const engine = effectiveEngine(prefs, config.configured);
    const chooseEngine = (next: Exclude<TtsEngine, 'auto'>) => {
      if (next !== engine || prefs.engine === 'auto') void savePrefs({ ...prefs, engine: next });
    };
    const SOURCES: { value: Exclude<TtsEngine, 'auto'>; label: string; description: string; disabled?: boolean }[] = [
      {
        value: 'local',
        label: '本机声音',
        description: local.supported ? '免费，不用账号' : '这台电脑的系统版本太低，用不了',
        disabled: !local.supported,
      },
      { value: 'volcengine', label: '豆包语音', description: config.configured ? '音色更多，可以选朗读风格' : '音色更多，可以选朗读风格；需要先连接' },
    ];
    const styleSection = (isLocal: boolean) => (
      <TtsStyleSection
        prefs={prefs}
        onDraft={setPrefs}
        onSave={savePrefs}
        local={isLocal}
        resourceId={config.effectiveResourceId}
        canPreview={isLocal ? local.ready : config.configured}
        previewState={preview?.key === 'style' ? preview.state : 'idle'}
        onTogglePreview={(text) => void togglePreview('style', text, isLocal ? prefs.localVoice : undefined)}
        speechRate={config.speechRate}
        onSpeechRateCommit={(rate) => void quickSave({ speechRate: rate }, `语速改为 ${(1 + rate / 100).toFixed(1)}×`)}
      />
    );
    return (
      <>
      <SettingsSection title="朗读声音">
        <div className="px-4 py-3">
          <RadioGroup value={engine} onValueChange={(v) => chooseEngine(v as Exclude<TtsEngine, 'auto'>)} className="grid grid-cols-2 gap-2" aria-label="朗读声音">
            {SOURCES.map((o) => (
              <Label
                key={o.value}
                htmlFor={`tts-engine-${o.value}`}
                className="flex cursor-pointer flex-col items-start gap-0.5 rounded-lg border p-3 font-normal transition-colors hover:bg-muted/40 has-[[data-state=checked]]:border-primary has-[[data-state=checked]]:bg-accent/50 has-[:disabled]:cursor-not-allowed has-[:disabled]:opacity-50"
              >
                <RadioGroupItem id={`tts-engine-${o.value}`} value={o.value} disabled={o.disabled} className="sr-only" />
                <span className="text-sm font-medium">{o.label}</span>
                <span className="text-xs text-muted-foreground">{o.description}</span>
              </Label>
            ))}
          </RadioGroup>
        </div>
      </SettingsSection>

      {engine === 'local' ? (
        <>
          <LocalVoiceSection
            status={local}
            selectedVoiceId={prefs.localVoice}
            onSelect={(id) => id !== prefs.localVoice && void savePrefs({ ...prefs, localVoice: id })}
            onTest={(id) => void togglePreview(id, PREVIEW_TEXT, id)}
            testingVoiceId={preview?.state === 'loading' ? preview.key : undefined}
            playingVoiceId={preview?.state === 'playing' ? preview.key : undefined}
            onOpenModels={onOpenModels}
          />
          {local.ready && styleSection(true)}
        </>
      ) : !config.configured ? (
        <SettingsSection title="音色">
          <SettingsRow label="豆包语音" description="未连接">
            <Button variant="outline" size="sm" onClick={onOpenService}>
              先连接豆包语音
            </Button>
          </SettingsRow>
        </SettingsSection>
      ) : (
        <>
      <SettingsSection
        title="音色"
        actions={
          <ToggleGroup type="single" value={gender} onValueChange={(v) => v && setGender(v as typeof gender)} className="rounded-lg bg-muted p-0.5" aria-label="按性别筛选">
            {(['all', 'female', 'male'] as const).map((g) => (
              <ToggleGroupItem key={g} value={g} className="h-7 rounded-md px-3 text-sm data-[state=on]:bg-background data-[state=on]:shadow-sm">
                {g === 'all' ? '全部' : g === 'female' ? '女声' : '男声'}
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
        }
      >
        <div className="space-y-3 px-4 py-3">
          <VoiceSelector
            voices={voices.filter((v) => gender === 'all' || v.gender === gender)}
            selectedVoiceId={config.defaultVoiceId}
            onVoiceSelect={chooseVoice}
            onVoiceTest={handleVoiceTest}
            testingVoiceId={preview?.state === 'loading' ? preview.key : undefined}
            playingVoiceId={preview?.state === 'playing' ? preview.key : undefined}
            disabled={!config.configured}
          />
          {!voices.some((v) => v.voiceId === config.defaultVoiceId) && (
            <p className="text-sm">
              正在用：<span className="font-mono text-xs">{config.defaultVoiceId}</span>
            </p>
          )}
          {showCustomVoice ? (
            <div className="flex gap-2">
              <Input value={customVoice} onChange={(e) => setCustomVoice(e.target.value)} placeholder="其他音色 ID，例如 en_female_xxx_uranus_bigtts" className="font-mono" aria-label="其他音色 ID" />
              <Button
                variant="outline"
                disabled={!customVoice.trim()}
                onClick={() => {
                  void quickSave({ defaultVoiceId: customVoice.trim() }, '已换成这个音色');
                  setShowCustomVoice(false);
                  setCustomVoice('');
                }}
              >
                使用
              </Button>
            </div>
          ) : (
            <Button variant="link" size="sm" className="h-auto p-0 text-muted-foreground" onClick={() => setShowCustomVoice(true)} disabled={!config.configured}>
              使用其他音色 ID…
            </Button>
          )}
        </div>
      </SettingsSection>

      {styleSection(false)}
        </>
      )}
      </>
    );
  }

  return (
    <SettingsPanel
      title={title}
      aside={
        config.configured ? (
          <Badge variant="outline" className="border-transparent bg-success-soft text-success">
            <CheckCircle2 /> 已配置
          </Badge>
        ) : (
          <Badge variant="outline" className="border-transparent bg-warning-soft text-warning">
            <CircleAlert /> 未配置
          </Badge>
        )
      }
    >
      {connection}

      <SettingsSection title="缓存">
        <SettingsRow
          label="语音缓存"
          description={
            cacheStats
              ? cacheStats.entries > 0
                ? `${cacheStats.entries} 条 · ${cacheStats.staleDays} 天没播放过 ${cacheStats.staleEntries} 条`
                : '还没有缓存'
              : undefined
          }
        >
          <div className="flex items-center gap-2">
            {cacheStats && (
              <span className="text-sm font-medium tabular-nums">{formatBytes(cacheStats.totalBytes)}</span>
            )}
            <Button
              variant="outline"
              size="sm"
              onClick={() => handleClearTTSCache(cacheStats?.staleDays ?? 30)}
              disabled={cacheLoading || !cacheStats || cacheStats.staleEntries === 0}
            >
              {cacheLoading && <Loader2 className="animate-spin" />}
              清理 {cacheStats?.staleDays ?? 30} 天没用的
            </Button>
            <Button
              variant="ghost"
              size="sm"
              className="text-muted-foreground hover:text-destructive"
              onClick={() => handleClearTTSCache(0)}
              disabled={cacheLoading || !cacheStats || cacheStats.entries === 0}
            >
              全部清空…
            </Button>
          </div>
        </SettingsRow>
      </SettingsSection>

      <TtsConfigModal
        isOpen={showEdit}
        config={config}
        saving={saving}
        onClose={() => {
          setShowEdit(false);
          setSaveError(null);
        }}
        onSave={handleSave}
        saveError={saveError}
      />

      <AlertDialog open={confirmDialog.isOpen} onOpenChange={(open) => !open && setConfirmDialog((prev) => ({ ...prev, isOpen: false }))}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{confirmDialog.title}</AlertDialogTitle>
            <AlertDialogDescription>{confirmDialog.message}</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>取消</AlertDialogCancel>
            <AlertDialogAction onClick={confirmDialog.onConfirm}>清理缓存</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </SettingsPanel>
  );
};
