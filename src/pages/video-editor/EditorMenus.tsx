import React, { useState } from 'react';
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Check, ChevronDown, Clapperboard, Layers, Pencil, Plus, Trash2 } from 'lucide-react';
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
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Input } from '@/components/ui/input';
import type { VideoPlanInfo } from '@/types/video';

/**
 * 剪辑编辑器顶栏的「规划」菜单（旁边是主按钮「生成场景片段」）：一个视频可以按不同主题 / 意图规划多批——
 * 切换、新建（新建对话框里选怎么开始）、改名、删除规划，查看切出的片段。AI 规划 / 自动切分在片段列表顶部。
 * 字幕整理（断句、补中文）在导入时、AI 规划与切分前自动完成；重新整理在播放器的「字幕」里（D64）。
 */

export interface PlanMenuProps {
  plans: VideoPlanInfo[];
  currentId: number;
  /** 每个规划切出了几段（起止与片段相同的短片） */
  cutCount: (plan: VideoPlanInfo) => number;
  /** 这个视频一共切出的片段 */
  clipCount: number;
  disabled?: boolean;
  onSwitch: (id: number) => void;
  /** 新建规划（打开新建对话框） */
  onCreate: () => void;
  onRename: (name: string) => Promise<boolean>;
  onDelete: () => void;
  onViewClips: () => void;
}

export const PlanMenu: React.FC<PlanMenuProps> = ({
  plans,
  currentId,
  cutCount,
  clipCount,
  disabled,
  onSwitch,
  onCreate,
  onRename,
  onDelete,
  onViewClips,
}) => {
  const current = plans.find((p) => p.id === currentId);
  const [renaming, setRenaming] = useState(false);
  const [name, setName] = useState('');
  const [deleting, setDeleting] = useState(false);

  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button variant="outline" size="sm" className="max-w-56" disabled={disabled}>
            <Layers />
            <span className="truncate">{current?.name ?? '规划'}</span>
            {plans.length > 1 && (
              <Badge variant="secondary" className="h-5 px-1.5 tabular-nums">
                {plans.length}
              </Badge>
            )}
            <ChevronDown className="opacity-60" />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" className="w-72">
          {plans.map((p) => (
            <DropdownMenuItem key={p.id} onSelect={() => onSwitch(p.id)}>
              <Check className={p.id === currentId ? 'opacity-100' : 'opacity-0'} />
              <span className="min-w-0 flex-1 truncate">{p.name}</span>
              <span className="text-xs text-muted-foreground tabular-nums">
                {p.plan.segments.length} 段{cutCount(p) > 0 && ` · 切出 ${cutCount(p)}`}
              </span>
            </DropdownMenuItem>
          ))}
          <DropdownMenuItem onSelect={onCreate}>
            <Plus />
            新建规划…
          </DropdownMenuItem>
          <DropdownMenuSeparator />
          <DropdownMenuItem
            onSelect={() => {
              setName(current?.name ?? '');
              setRenaming(true);
            }}
          >
            <Pencil />
            改名…
          </DropdownMenuItem>
          <DropdownMenuItem variant="destructive" onSelect={() => setDeleting(true)} disabled={plans.length <= 1}>
            <Trash2 />
            删除这个规划…
          </DropdownMenuItem>
          {clipCount > 0 && (
            <>
              <DropdownMenuSeparator />
              <DropdownMenuItem onSelect={onViewClips}>
                <Clapperboard />
                查看场景片段（{clipCount}）
              </DropdownMenuItem>
            </>
          )}
        </DropdownMenuContent>
      </DropdownMenu>

      <Dialog open={renaming} onOpenChange={setRenaming}>
        <DialogContent className="sm:max-w-md" aria-describedby={undefined}>
          <DialogHeader>
            <DialogTitle>规划改名</DialogTitle>
          </DialogHeader>
          <Input
            value={name}
            maxLength={30}
            autoFocus
            placeholder="如：点餐场景"
            onChange={(e) => setName(e.target.value)}
            onKeyDown={async (e) => {
              if (e.key === 'Enter' && name.trim() && (await onRename(name.trim()))) setRenaming(false);
            }}
          />
          <DialogFooter>
            <Button variant="outline" onClick={() => setRenaming(false)}>
              取消
            </Button>
            <Button
              disabled={!name.trim()}
              onClick={async (e) => {
                e.preventDefault();
                if (await onRename(name.trim())) setRenaming(false);
              }}
            >
              保存
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <AlertDialog open={deleting} onOpenChange={setDeleting}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>删除规划「{current?.name}」？</AlertDialogTitle>
            <AlertDialogDescription>规划里的片段安排会删除；已经切出的场景片段保留在视频库里。</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>取消</AlertDialogCancel>
            <AlertDialogAction variant="destructive" onClick={onDelete}>
              删除
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  );
};
