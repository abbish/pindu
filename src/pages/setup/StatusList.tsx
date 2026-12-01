import React from 'react';
import { Circle, CircleCheck, CircleMinus, Loader2 } from 'lucide-react';
import { Button } from '@/components/ui/button';
import type { SetupStep } from '@/navigation';
import type { SetupStatus } from '@/types/setup';

export interface StatusItem {
  key: string;
  label: string;
  /** ready 已准备好 / todo 还没设置 / downloading 正在后台下载 / unavailable 这台电脑用不了 */
  state: 'ready' | 'todo' | 'downloading' | 'unavailable';
  value: string;
  /** 还没设置时「去设置」跳到哪一屏 */
  step: SetupStep;
}

/** 各项现状（准备好了一屏用）；speakDownloading / speechDownloading：开口说的模型、本机朗读声音正在后台下载 */
export function statusItems(status: SetupStatus, speakDownloading = false, speechDownloading = false): StatusItem[] {
  const { ai, localModels: m } = status;
  const speakReady = m.dictation && m.pronunciation;
  return [
    { key: 'learner', label: '学习者', state: status.learnerSet ? 'ready' : 'todo', value: status.learnerSet ? '已设置' : '还没选', step: 'learner' },
    { key: 'ai', label: 'AI 服务', state: ai.ready ? 'ready' : 'todo', value: ai.ready ? [ai.providerName, ai.modelName].filter(Boolean).join(' · ') : '还没连接', step: 'ai' },
    status.speechReady || !speechDownloading
      ? { key: 'speech', label: '朗读声音', state: status.speechReady ? 'ready' : 'todo', value: status.speechReady ? '可以朗读' : '还没设置', step: 'speech' }
      : { key: 'speech', label: '朗读声音', state: 'downloading', value: '正在后台下载', step: 'speech' },
    m.supported
      ? speakReady || !speakDownloading
        ? { key: 'speak', label: '开口说', state: speakReady ? 'ready' : 'todo', value: speakReady ? '可以用' : '模型还没下载', step: 'speak' }
        : { key: 'speak', label: '开口说', state: 'downloading', value: '正在后台下载', step: 'speak' }
      : { key: 'speak', label: '开口说', state: 'unavailable', value: '这台电脑的系统版本太低', step: 'speak' },
  ];
}

const ICON = {
  ready: <CircleCheck className="size-5 text-primary" />,
  todo: <Circle className="size-5 text-muted-foreground" />,
  downloading: <Loader2 className="size-5 animate-spin text-muted-foreground" />,
  unavailable: <CircleMinus className="size-5 text-muted-foreground" />,
};

export const StatusList: React.FC<{ items: StatusItem[]; onGo: (step: SetupStep) => void }> = ({ items, onGo }) => (
  <ul className="divide-y rounded-xl border bg-card">
    {items.map((item) => (
      <li key={item.key} className="flex min-h-12 items-center gap-3 px-4 py-2">
        {ICON[item.state]}
        <span className="font-medium">{item.label}</span>
        <span className="ml-auto truncate text-sm text-muted-foreground">{item.value}</span>
        {item.state === 'todo' && (
          <Button variant="outline" size="sm" onClick={() => onGo(item.step)}>
            去设置
          </Button>
        )}
      </li>
    ))}
  </ul>
);
