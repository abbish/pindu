import React, { useState } from 'react';
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { BookA, BookOpen, FileQuestion, Headphones, History, Loader2, MoreHorizontal, Pencil, Sparkles, Trash2 } from 'lucide-react';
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
import { Button } from '@/components/ui/button';
import { Card } from '@/components/ui/card';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Input } from '@/components/ui/input';
import { Progress } from '@/components/ui/progress';
import { EmptyState } from '@/components/EmptyState/EmptyState';
import { PracticeRecordsDialog } from '@/components/PracticeHistory';
import { InlineError } from '@/components/InlineError';
import { STOPPING_STAGE, jobPercent } from '@/components/Jobs';
import { useToast } from '@/components/Toast/ToastContainer';
import { useElapsed } from '@/hooks/useElapsed';
import { jobService } from '@/services/jobService';
import { passageService } from '@/services/passageService';
import { formatDuration, formatRelative } from '@/utils/datetime';
import { setPracticeLine, specSummary } from '@/utils/passage';
import type { Job } from '@/types/job';
import type { NavigateFn } from '@/navigation';
import type { PassageMode, QuestionSetSpec, QuestionSetSummary } from '@/types/passage';

/** 各练习方式的图标 */
export const ModeIcon: React.FC<{ mode: PassageMode; className?: string }> = ({ mode, className }) =>
  mode === 'listening' ? <Headphones className={className} /> : mode === 'vocab' ? <BookA className={className} /> : <FileQuestion className={className} />;

/** 题组卡片的外框与左侧图标（已生成的题组与生成中的共用，生成中的图标转圈） */
export const SetCard: React.FC<{ mode: PassageMode; busy?: boolean; children: React.ReactNode }> = ({ mode, busy, children }) => (
  <Card className="flex-row items-center gap-4 px-5 py-4">
    <div className="flex size-10 shrink-0 items-center justify-center rounded-lg bg-muted text-muted-foreground">
      {busy ? <Loader2 className="size-5 animate-spin text-primary" /> : <ModeIcon mode={mode} className="size-5" />}
    </div>
    {children}
  </Card>
);

/** 题组：名称、题型与难度、练过几次与最近成绩（D86）；开始练习；⋯ 练习记录 / 改名 / 删除 */
export const QuestionSetRow: React.FC<{ set: QuestionSetSummary; onStart: () => void; onRecords: () => void; onRename: () => void; onDelete: () => void }> = ({ set, onStart, onRecords, onRename, onDelete }) => (
  <SetCard mode={set.mode}>
    <div className="min-w-0 flex-1">
      <div className="flex items-center gap-2">
        <span className="font-semibold">{set.name}</span>
        <span className="text-xs text-muted-foreground">{formatRelative(set.createdAt)}</span>
      </div>
      <div className="mt-0.5 truncate text-sm text-muted-foreground">{specSummary(set.spec)}</div>
    </div>
    {set.completedAttempts > 0 ? (
      <Button variant="ghost" size="sm" className="text-muted-foreground tabular-nums" onClick={onRecords} title="查看这套题的练习记录">
        {setPracticeLine(set)}
      </Button>
    ) : (
      <span className="text-sm text-muted-foreground">{setPracticeLine(set)}</span>
    )}
    <Button variant="outline" onClick={onStart} title={set.hasOpenAttempt ? '上次没做完，接着做' : undefined}>
      {set.mode === 'listening' ? <Headphones /> : set.mode === 'vocab' ? <BookA /> : <BookOpen />}
      {set.hasOpenAttempt ? '接着做' : '开始练习'}
    </Button>
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button variant="ghost" size="icon" aria-label="更多操作">
          <MoreHorizontal />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        <DropdownMenuItem onSelect={onRecords}>
          <History />
          练习记录
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={onRename}>
          <Pencil />
          改名…
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <DropdownMenuItem variant="destructive" onSelect={onDelete}>
          <Trash2 />
          删除题组…
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  </SetCard>
);

/** 生成中的题组：和题组同样的卡片（名称、题型与难度在提交时就定了），右侧换成进度与停止 */
export const PendingSetRow: React.FC<{ job: Job; mode: PassageMode }> = ({ job, mode }) => {
  const detail = job.detail as { name?: string | null; spec?: QuestionSetSpec } | null;
  const [stopping, setStopping] = useState(false);
  const elapsed = useElapsed(job.startedAt, true);
  const status = stopping || job.stage === STOPPING_STAGE ? STOPPING_STAGE : job.status === 'queued' ? '排队中' : `正在出题${elapsed !== null ? ` · 已用 ${formatDuration(elapsed * 1000)}` : ''}`;
  const stop = async () => {
    setStopping(true);
    if (!(await jobService.cancel(job.id)).success) setStopping(false);
  };
  return (
    <SetCard mode={mode} busy>
      <div className="min-w-0 flex-1" role="status">
        <div className="flex items-center gap-2">
          <span className="font-semibold">{detail?.name || '新题组'}</span>
          <span className="text-xs text-muted-foreground">{status}</span>
        </div>
        {detail?.spec && <div className="mt-0.5 truncate text-sm text-muted-foreground">{specSummary(detail.spec)}</div>}
        <Progress value={jobPercent(job)} className="mt-2 h-1.5 w-full max-w-sm [&>[data-slot=progress-indicator]]:bg-brand" aria-label="生成进度" />
      </div>
      <Button variant="outline" onClick={stop} disabled={stopping}>
        停止
      </Button>
    </SetCard>
  );
};


export interface QuestionSetListProps {
  mode: PassageMode;
  sets: QuestionSetSummary[];
  /** 正在生成的这种题组（后台任务） */
  pending: Job[];
  emptyTitle: string;
  emptyDescription?: string;
  /** 打开生成题组弹窗 */
  onGenerate: () => void;
  onStart: (setId: number) => void;
  /** 改名、删除之后刷新 */
  onChanged: () => void;
  /** 练习记录里回看 / 接着做 */
  onNavigate?: NavigateFn;
}

/**
 * 一种练习方式的题组列表（短文、场景片段、词汇本共用，D69）：生成中的在前，没有题组时是空状态与「生成题组」；
 * 每套题可开始练习、改名、删除。
 */
export const QuestionSetList: React.FC<QuestionSetListProps> = ({ mode, sets, pending, emptyTitle, emptyDescription, onGenerate, onStart, onChanged, onNavigate }) => {
  const toast = useToast();
  /** 打开练习记录的题组 */
  const [recordsOf, setRecordsOf] = useState<QuestionSetSummary | null>(null);
  const [setToDelete, setSetToDelete] = useState<QuestionSetSummary | null>(null);
  /** 改名中的题组与输入框里的名称；renameError：保存失败的原因（留在弹窗里） */
  const [renamingSet, setRenamingSet] = useState<{ set: QuestionSetSummary; name: string } | null>(null);
  const [renameError, setRenameError] = useState<string | null>(null);

  const renameSet = async () => {
    if (!renamingSet) return;
    if (renamingSet.name.trim() === renamingSet.set.name) return setRenamingSet(null);
    const result = await passageService.renameQuestionSet(renamingSet.set.id, renamingSet.name);
    if (!result.success) return setRenameError(result.error);
    setRenamingSet(null);
    onChanged();
  };

  const removeSet = async () => {
    if (!setToDelete) return;
    const result = await passageService.deleteQuestionSet(setToDelete.id);
    setSetToDelete(null);
    if (result.success) {
      toast.showSuccess('已删除题组');
      onChanged();
    } else {
      toast.showError('无法删除题组', result.error);
    }
  };

  return (
    <>
      {pending.length > 0 && (
        <div className="mb-3 flex flex-col gap-3">
          {pending.map((job) => (
            <PendingSetRow key={job.id} job={job} mode={mode} />
          ))}
        </div>
      )}
      {sets.length === 0 && pending.length === 0 ? (
        <EmptyState icon={<ModeIcon mode={mode} />} title={emptyTitle} description={emptyDescription}>
          <Button onClick={onGenerate}>
            <Sparkles />
            生成题组
          </Button>
        </EmptyState>
      ) : (
        <div className="flex flex-col gap-3">
          {sets.map((s) => (
            <QuestionSetRow key={s.id} set={s} onStart={() => onStart(s.id)} onRecords={() => setRecordsOf(s)} onRename={() => (setRenameError(null), setRenamingSet({ set: s, name: s.name }))} onDelete={() => setSetToDelete(s)} />
          ))}
        </div>
      )}

      <PracticeRecordsDialog
        open={recordsOf !== null}
        onOpenChange={(o) => !o && setRecordsOf(null)}
        title={`「${recordsOf?.name ?? ''}」的练习记录`}
        query={{ setId: recordsOf?.id }}
        onNavigate={onNavigate}
      />

      {/* 改名是表单，用普通弹窗（确认弹窗只用于确认危险操作，D83） */}
      <Dialog open={renamingSet !== null} onOpenChange={(o) => !o && setRenamingSet(null)}>
        <DialogContent className="sm:max-w-md" aria-describedby={undefined}>
          <DialogHeader>
            <DialogTitle>题组改名</DialogTitle>
          </DialogHeader>
          <Input
            value={renamingSet?.name ?? ''}
            maxLength={30}
            onChange={(e) => {
              setRenameError(null);
              setRenamingSet((r) => (r ? { ...r, name: e.target.value } : r));
            }}
            onKeyDown={(e) => e.key === 'Enter' && !e.nativeEvent.isComposing && void renameSet()}
            aria-label="题组名称"
            autoFocus
          />
          {renameError && <InlineError title="无法改名">{renameError}</InlineError>}
          <DialogFooter>
            <Button variant="outline" onClick={() => setRenamingSet(null)}>
              取消
            </Button>
            <Button onClick={() => void renameSet()} disabled={!renamingSet?.name.trim()}>
              保存
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <AlertDialog open={setToDelete !== null} onOpenChange={(open) => !open && setSetToDelete(null)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>删除题组「{setToDelete?.name}」？</AlertDialogTitle>
            <AlertDialogDescription>将同时删除该题组的练习记录。</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>取消</AlertDialogCancel>
            <AlertDialogAction variant="destructive" onClick={removeSet}>
              删除题组
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  );
};
