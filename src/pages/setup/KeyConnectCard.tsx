import React from 'react';
import { openUrl } from '@tauri-apps/plugin-opener';
import { CircleCheck, ExternalLink } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { InlineError } from '@/components/InlineError';
import { cn } from '@/lib/utils';
import type { SetupPrimary } from './SetupFrame';

export interface KeyConnectResult {
  /** 连上了：显示的那一行（如「已连接，正在用 DeepSeek V4.1 Flash」）+ 可选的一句补充 */
  ok?: { text: string; detail?: string };
  /** 没连上：原因（要回官网的，卡片右上角就有「打开官网」） */
  error?: { title?: string; message: string };
}

/**
 * 有密钥输入的一屏，底栏主按钮怎么显示：正在连接 → 已连接（打勾，随后自动下一屏）→ 粘贴了密钥就是「连接」→
 * 进来前就连好了是「继续」→ 否则「跳过」
 */
export function keyPrimary(opts: { connecting: boolean; ok: boolean; key: string; ready: boolean; onConnect: () => void; onNext: () => void }): SetupPrimary {
  if (opts.connecting) return { label: '正在连接', busy: true };
  if (opts.ok) return { label: '已连接', done: true };
  if (opts.key.trim()) return { label: '连接', onClick: opts.onConnect };
  if (opts.ready) return { label: '继续', onClick: opts.onNext };
  return { label: '跳过', onClick: opts.onNext, skip: true };
}

export interface KeyConnectCardProps {
  /** 去官网拿密钥的文字步骤 */
  steps: string[];
  /** 容易拿错的密钥 */
  caution?: string;
  /** 「打开官网」打开的页面 */
  url: string;
  /** 已经连好的（进入这一屏前就设好了；这次没连过时显示） */
  connected?: string | null;
  value: string;
  onChange: (key: string) => void;
  /** 在输入框里按回车：同底栏的「连接」 */
  onSubmit: () => void;
  /** 正在连接或已经连上：输入框不能改 */
  locked: boolean;
  result: KeyConnectResult | null;
}

/**
 * 设置向导里「拿密钥 → 粘贴」的卡片（连接 AI 服务、朗读声音共用，保证两屏一样）：
 * 上面是文字步骤与右上角「打开官网」，下面是密钥输入框，结果与原因在最下面同一个位置。「连接」在底栏。
 */
export const KeyConnectCard: React.FC<KeyConnectCardProps> = ({ steps, caution, url, connected, value, onChange, onSubmit, locked, result }) => {
  return (
    <div className="space-y-5 rounded-xl border bg-card p-5">
      <div className="flex items-start justify-between gap-4">
        <div className="space-y-2">
          <ol className="list-decimal space-y-1 pl-5 text-sm">
            {steps.map((s) => (
              <li key={s}>{s}</li>
            ))}
          </ol>
          {caution && <p className="pl-5 text-xs text-muted-foreground">{caution}</p>}
        </div>
        <Button variant="outline" size="sm" className="shrink-0" onClick={() => void openUrl(url)}>
          <ExternalLink />
          打开官网
        </Button>
      </div>
      <Input
        type="password"
        autoComplete="off"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => e.key === 'Enter' && !e.nativeEvent.isComposing && value.trim() && !locked && onSubmit()}
        placeholder="粘贴密钥"
        aria-label="密钥"
        className={cn('font-mono', result?.ok && 'border-primary')}
        readOnly={locked}
      />
      {result?.ok ? (
        <div className="animate-in fade-in slide-in-from-top-1 space-y-1 text-sm duration-200">
          <p className="flex items-center gap-2 font-medium">
            <CircleCheck className="size-4 text-primary" />
            {result.ok.text}
          </p>
          {result.ok.detail && <p className="pl-6 text-muted-foreground select-text">{result.ok.detail}</p>}
        </div>
      ) : result?.error ? (
        <InlineError title={result.error.title}>
          {result.error.message}
        </InlineError>
      ) : connected ? (
        <p className="flex items-center gap-2 text-sm text-muted-foreground">
          <CircleCheck className="size-4 text-primary" />
          {connected}
        </p>
      ) : null}
    </div>
  );
};
