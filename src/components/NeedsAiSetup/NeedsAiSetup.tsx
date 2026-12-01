import React, { useEffect, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { NEEDS_AI_EVENT } from '@/api/client';
import type { NeedsAiDetail } from '@/hooks/useSetupStatus';
import type { NavigateFn, Route } from '@/navigation';

export interface NeedsAiSetupHostProps {
  /** 当前页面（没指定回到哪里时，连好后回到这里） */
  route: Route;
  onNavigate: NavigateFn;
}

/**
 * 「需要先连接 AI 服务」（App 级）：打开整页靠 AI 的功能、或某个命令因为没连 AI 服务失败时弹出，
 * 「去连接」打开设置向导的连接 AI 服务一屏，连好后回到要去的地方。
 */
export const NeedsAiSetupHost: React.FC<NeedsAiSetupHostProps> = ({ route, onNavigate }) => {
  /** 连好后去哪里、不连就回哪里（弹出时所在的页面） */
  const [target, setTarget] = useState<{ returnTo: Route; backTo: Route } | null>(null);
  const routeRef = useRef(route);
  routeRef.current = route;

  useEffect(() => {
    const onNeeds = (e: Event) => {
      // 已经在设置向导里：不再弹
      if (routeRef.current.page === 'setup') return;
      const here = routeRef.current;
      setTarget({ returnTo: (e as CustomEvent<NeedsAiDetail | undefined>).detail?.returnTo ?? here, backTo: here });
    };
    window.addEventListener(NEEDS_AI_EVENT, onNeeds);
    return () => window.removeEventListener(NEEDS_AI_EVENT, onNeeds);
  }, []);

  return (
    <Dialog open={target !== null} onOpenChange={(open) => !open && setTarget(null)}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>需要先连接 AI 服务</DialogTitle>
          <DialogDescription>连接后就能使用这个功能。</DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <Button variant="outline" onClick={() => setTarget(null)}>
            取消
          </Button>
          <Button
            onClick={() => {
              if (target) onNavigate('setup', { step: 'ai', ...target });
              setTarget(null);
            }}
          >
            去连接
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
};
