import React, { useState } from 'react';
import { CircleCheck, Sparkles } from 'lucide-react';
import { cn } from '@/lib/utils';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import { setupService } from '@/services/setupService';
import type { SetupStatus } from '@/types/setup';
import { KeyConnectCard, keyPrimary, type KeyConnectResult } from './KeyConnectCard';
import { PROVIDER_GUIDES, type ProviderGuide } from './providerGuides';
import { ChoiceContent, choiceCardClass, choiceGridClass, SetupField, SetupFrame, useAutoNext, type SetupFrameProps } from './SetupFrame';

export interface AiStepProps extends Pick<SetupFrameProps, 'onBack' | 'backLabel' | 'hideSkip' | 'onLater'> {
  status: SetupStatus | null;
  onNext: () => void;
  /** 连上以后刷新现状 */
  onConnected: () => void;
}

/**
 * 连接 AI 服务：选一家 → 照步骤去官网拿密钥 → 粘贴进来 → 底栏「连接」一步连好（存密钥、挑模型、试一句、设为默认）。
 * 连接时整屏锁住；连上后主按钮变成「已连接 ✓」，停一下自动滑到下一屏。
 */
export const AiStep: React.FC<AiStepProps> = ({ status, onNext, onConnected, ...frame }) => {
  const [provider, setProvider] = useState<ProviderGuide['key'] | ''>('');
  const [apiKey, setApiKey] = useState('');
  const [connecting, setConnecting] = useState(false);
  const [result, setResult] = useState<KeyConnectResult | null>(null);
  const guide = PROVIDER_GUIDES.find((g) => g.key === provider);
  const ok = Boolean(result?.ok);
  const locked = connecting || ok;
  useAutoNext(ok, onNext);

  const connect = async () => {
    if (!guide || !apiKey.trim() || locked) return;
    setConnecting(true);
    setResult(null);
    const r = await setupService.connectAi({ preset: guide.key, apiKey: apiKey.trim() });
    setConnecting(false);
    if (!r.success) {
      setResult({ error: { title: `无法连接 ${guide.name}`, message: r.error } });
      return;
    }
    const { model, greeting, failure } = r.data;
    if (r.data.ok && model) {
      setResult({ ok: { text: `已连接，正在用 ${model.displayName}`, detail: greeting ? `「${greeting}」` : undefined } });
      onConnected();
    } else if (failure) {
      setResult({ error: { message: failure.message } });
    } else {
      setResult({ error: { title: `无法连接 ${guide.name}`, message: '请再试一次' } });
    }
  };

  // 进来之前就连好的那一家
  const ready = Boolean(status?.ai.ready);
  const connected = ready && status ? `已连接 ${[status.ai.providerName, status.ai.modelName].filter(Boolean).join(' · ')}` : null;

  return (
    <SetupFrame
      {...frame}
      icon={<Sparkles />}
      title="连接 AI 服务"
      description="讲解、出题、整理材料和 AI 老师都靠它"
      primary={keyPrimary({ connecting, ok, key: guide ? apiKey : '', ready, onConnect: () => void connect(), onNext })}
    >
      <SetupField label="选一家">
        <ToggleGroup
          type="single"
          spacing={3}
          value={provider}
          onValueChange={(v) => {
            if (!v || locked) return;
            setProvider(v as ProviderGuide['key']);
            setApiKey('');
            setResult(null);
          }}
          disabled={locked}
          className={cn(choiceGridClass, 'grid-cols-4')}
          aria-label="AI 服务商"
        >
          {PROVIDER_GUIDES.map((g) => (
            <ToggleGroupItem key={g.key} value={g.key} className={cn(choiceCardClass, 'h-20 data-[state=on]:disabled:opacity-100')}>
              <ChoiceContent label={g.name} hint={g.hint} />
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
      </SetupField>
      {!guide && connected && (
        <p className="flex items-center gap-2 text-sm text-muted-foreground">
          <CircleCheck className="size-4 text-primary" />
          {connected}
        </p>
      )}
      {guide && (
        <div className="animate-in fade-in slide-in-from-top-2 duration-200 motion-reduce:animate-none">
          <KeyConnectCard
            steps={guide.steps}
            caution={guide.caution}
            url={guide.url}
            connected={connected}
            value={apiKey}
            onChange={setApiKey}
            onSubmit={() => void connect()}
            locked={locked}
            result={result}
          />
        </div>
      )}
    </SetupFrame>
  );
};
