import React from 'react';
import { Mic, Sparkles, UserRound, Volume2 } from 'lucide-react';
import { SetupField, SetupFrame } from './SetupFrame';

/** 接下来要设置的几样（与后面各屏一一对应）：只是说明，不能点，所以不做成卡片 */
const AHEAD: { icon: React.ElementType; title: string; hint: string }[] = [
  { icon: UserRound, title: '学习者', hint: '讲解的难度与方式' },
  { icon: Sparkles, title: 'AI 服务', hint: '讲解、出题、整理素材' },
  { icon: Volume2, title: '朗读声音', hint: '单词与句子朗读' },
  { icon: Mic, title: '开口说', hint: '跟读打分、对话练习' },
];

/** 欢迎：应用图标 + 一句话 + 接下来要设置的几样；左「稍后设置」（直接结束向导），右「开始」 */
export const WelcomeStep: React.FC<{ onNext: () => void; onLater: () => void; finishing: boolean }> = ({ onNext, onLater, finishing }) => (
  <SetupFrame
    bareIcon
    icon={<img src="/logo-maskable.png" alt="" className="mb-2 size-20 rounded-[22px] shadow-sm" draggable={false} />}
    title="欢迎使用拼读"
    description="把身边的英语材料，变成每天能学、能练、能复习的内容"
    primary={{ label: '开始', onClick: onNext, disabled: finishing }}
    onLater={onLater}
  >
    <SetupField label="接下来设置">
      <ul className="grid grid-cols-2 gap-x-10 gap-y-5 border-t pt-5">
        {AHEAD.map(({ icon: Icon, title, hint }) => (
          <li key={title} className="flex items-start gap-3">
            <Icon className="mt-0.5 size-5 shrink-0 text-muted-foreground" aria-hidden />
            <div className="min-w-0">
              <p className="text-sm font-medium">{title}</p>
              <p className="truncate text-xs text-muted-foreground">{hint}</p>
            </div>
          </li>
        ))}
      </ul>
    </SetupField>
  </SetupFrame>
);
