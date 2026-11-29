import { useState } from 'react';
import { History, MessagesSquare } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { DropdownMenuItem } from '@/components/ui/dropdown-menu';
import type { NavigateFn } from '@/navigation';
import type { DialogueKind } from '@/types/dialogue';
import { DialogueHistoryDialog } from './DialogueHistoryDialog';

/**
 * 各素材详情页（词汇本、短文 / 场景片段、视频、试卷、学习计划）的对话练习入口（D95）：
 * 页头的「对话练习」按钮、⋯ 菜单里的「对话练习记录…」、记录弹窗（放在页面里任意位置）。
 * @param blocked 不能练的原因（如词汇本还没有词）；有时按钮置灰并提示
 * @param size 按钮大小（整窗页面的顶栏用 sm）
 */
export function useDialogueEntry(kind: DialogueKind, refId: number, onNavigate: NavigateFn | undefined, blocked?: string | null, size?: 'sm') {
  const [history, setHistory] = useState(false);
  const button = (
    <Button
      variant="outline"
      size={size}
      disabled={Boolean(blocked)}
      title={blocked || '跟 AI 老师打一通英语电话，聊聊这份素材'}
      onClick={() => onNavigate?.('dialogue-practice', { kind, refId })}
    >
      <MessagesSquare />
      对话练习
    </Button>
  );
  const menuItem = (
    <DropdownMenuItem onSelect={() => setHistory(true)}>
      <History />
      对话练习记录…
    </DropdownMenuItem>
  );
  const dialog = (
    <DialogueHistoryDialog
      open={history}
      onOpenChange={setHistory}
      kind={kind}
      refId={refId}
      onOpenRecord={(dialogueId) => onNavigate?.('dialogue-practice', { kind, refId, dialogueId })}
    />
  );
  return { button, menuItem, dialog, openHistory: () => setHistory(true) };
}
