import React from 'react';
import { X } from 'lucide-react';
import { Button } from '@/components/ui/button';

export interface PracticeFrameProps {
  /** 左上角 ×：离开（回到进来的地方；练习中由页面先确认） */
  onExit: () => void;
  exitLabel?: string;
  /** 顶栏中间：今天的步骤条（TodayStepper）或这一项的名字 */
  center?: React.ReactNode;
  /** 顶栏右边：计时、暂停等这一项自己的状态与操作 */
  right?: React.ReactNode;
  /** 内容区的滚动容器（页面要滚回顶部、定位题目时用） */
  mainRef?: React.Ref<HTMLElement>;
  children: React.ReactNode;
}

/**
 * 练习的整窗框架（D80 / D83）：单词拼读、做题、听写、结果页、今天的总结都用它——顶栏左边 ×、中间今天的步骤条、
 * 右边这一项的计时与暂停，下面是内容。一天的练习从开始到总结都在这个框架里，不跳到带侧边栏的页面。
 */
export const PracticeFrame: React.FC<PracticeFrameProps> = ({ onExit, exitLabel = '离开', center, right, mainRef, children }) => (
  <div className="flex h-svh flex-col overflow-hidden bg-background">
    <header className="flex h-14 shrink-0 items-center gap-4 border-b px-4 select-none">
      <Button variant="ghost" size="icon" aria-label={exitLabel} title={exitLabel} onClick={onExit}>
        <X />
      </Button>
      <div className="flex min-w-0 flex-1 justify-center">{center}</div>
      {/* 右边没有东西时留出和 × 一样宽的位置，让中间真的居中 */}
      {right ? <div className="flex shrink-0 items-center gap-3">{right}</div> : <span className="size-9 shrink-0" aria-hidden />}
    </header>
    <main ref={mainRef} className="min-h-0 flex-1 overflow-y-auto">
      {children}
    </main>
  </div>
);
