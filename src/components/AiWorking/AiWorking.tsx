import React, { useState } from 'react';
import { Loader2 } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { useElapsed } from '@/hooks/useElapsed';
import { formatDuration } from '@/utils/datetime';

/**
 * 需要等 AI 结果才能继续的操作（生成单词、选词、挑选词汇等十几秒到一分钟）：在结果的位置显示
 * 「正在…」（说在做什么，不说 AI 在做）+ 已用时间 + 「停止」。停止跟着等待的内容放在一起（D84，
 * 和后台任务的进度面板一样），不另放到页面或弹窗底部：等待时底栏没有别的事可做，单独一个停止按钮很突兀。
 */
export const AiWorking: React.FC<{ title: string; detail?: React.ReactNode; onStop?: () => void }> = ({ title, detail, onStop }) => {
  const [since] = useState(() => Date.now());
  const elapsed = useElapsed(since);
  return (
    <div className="flex h-full flex-col items-center justify-center gap-3 py-10 text-center" role="status">
      <span className="flex size-12 items-center justify-center rounded-full bg-accent">
        <Loader2 className="size-6 animate-spin text-primary" />
      </span>
      <div className="font-medium">{title}</div>
      <div className="max-w-md text-sm text-muted-foreground">
        {detail}
        {detail ? ' · ' : ''}已用 {formatDuration((elapsed ?? 0) * 1000)}
      </div>
      {onStop && (
        <Button variant="outline" size="sm" className="mt-1" onClick={onStop}>
          停止
        </Button>
      )}
    </div>
  );
};
