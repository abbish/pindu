import React from 'react';
import { X } from 'lucide-react';
import { Button } from '@/components/ui/button';

export interface PracticeFrameProps {
  /** 左上角 ×：离开（回到进来的地方） */
  onExit: () => void;
  exitLabel?: string;
  /** 顶栏中间：今天的步骤条（TodayStepper） */
  center?: React.ReactNode;
  children: React.ReactNode;
}

/**
 * 练习的整窗框架（D80）：结果页、今天的总结与练习页同一个样子——顶栏左边 ×、中间今天的步骤条，下面是内容。
 * 一天的练习从开始到总结都在这个框架里，不跳到带侧边栏的页面。
 */
export const PracticeFrame: React.FC<PracticeFrameProps> = ({ onExit, exitLabel = '离开', center, children }) => (
  <div className="flex h-svh flex-col overflow-hidden bg-background">
    <header className="flex h-14 shrink-0 items-center gap-4 border-b px-4 select-none">
      <Button variant="ghost" size="icon" aria-label={exitLabel} title={exitLabel} onClick={onExit}>
        <X />
      </Button>
      <div className="flex min-w-0 flex-1 justify-center">{center}</div>
      <span className="size-9 shrink-0" aria-hidden />
    </header>
    <main className="min-h-0 flex-1 overflow-y-auto">{children}</main>
  </div>
);
