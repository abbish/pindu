import React from 'react';
import { Ban, CheckCircle2, Clock, Loader2, X, XCircle } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Progress } from '@/components/ui/progress';
import { cn } from '@/lib/utils';
import { toUserMessage, type AppErrorCode } from '@/api/errors';
import { formatDuration, formatRelative, instantMs } from '@/utils/datetime';
import { formatBytes } from '@/utils/fileSize';
import { jobSteps, type Job } from '@/types/job';

const STATUS_META: Record<Job['status'], { label: string; icon: React.ComponentType<{ className?: string }>; className: string }> = {
  queued: { label: '排队中', icon: Clock, className: 'text-muted-foreground' },
  running: { label: '进行中', icon: Loader2, className: 'animate-spin text-primary' },
  succeeded: { label: '已完成', icon: CheckCircle2, className: 'text-success' },
  failed: { label: '失败', icon: XCircle, className: 'text-destructive' },
  cancelled: { label: '已停止', icon: Ban, className: 'text-muted-foreground' },
};

/** 失败原因（用户能看懂的一句话） */
export function jobErrorText(job: Job): string {
  if (!job.error) return '请再试一次';
  return toUserMessage(job.error.message, job.error.code as AppErrorCode);
}

/** 进度按字节报告的任务（设备互传）：数量显示成大小 */
const BYTE_JOBS = new Set(['lan_send', 'lan_receive']);

/** 进度数量「3 / 10」「12.5 MB / 80 MB」；没有确定总数时为 null */
export function jobCount(job: Job, sep = '/'): string | null {
  if (job.total <= 0) return null;
  return BYTE_JOBS.has(job.kind) ? `${formatBytes(job.current)} / ${formatBytes(job.total)}` : `${job.current}${sep}${job.total}`;
}

/** 进度百分比；不确定时按已用时间给一个渐近值（不到 100） */
export function jobPercent(job: Job, now = Date.now()): number {
  if (job.status === 'succeeded') return 100;
  // 还在排队：没开始，进度条空着
  if (job.status === 'queued') return 0;
  if (job.total > 0) return Math.min(100, (job.current / job.total) * 100);
  const elapsed = job.startedAt ? (now - instantMs(job.startedAt)) / 1000 : 0;
  return Math.min(90, 8 + elapsed * 1.2);
}

/** 任务组的各步（D76）：每步一行，状态图标 + 名字 + 状态（进行中时是它的阶段）；不是组任务时不显示 */
export const JobStepList: React.FC<{ job: Job; className?: string }> = ({ job, className }) => {
  const steps = jobSteps(job);
  if (steps.length === 0) return null;
  return (
    <ul className={cn('space-y-0.5 pt-0.5', className)}>
      {steps.map((s) => {
        const m = STATUS_META[s.status];
        const StepIcon = m.icon;
        return (
          <li key={s.id} className="flex items-center gap-1.5 text-xs text-muted-foreground">
            <StepIcon className={cn('size-3 shrink-0', m.className)} />
            <span className="min-w-0 flex-1 truncate" title={s.title}>
              {s.title}
            </span>
            <span className="shrink-0">{s.status === 'running' && s.stage ? s.stage : s.status === 'queued' ? '等前面的做完' : m.label}</span>
          </li>
        );
      })}
    </ul>
  );
};

export interface JobItemProps {
  job: Job;
  onCancel: (job: Job) => void;
  onOpen: (job: Job) => void;
  onRemove: (job: Job) => void;
}

/** 任务列表的一行：状态、标题、阶段 / 原因、进度条、操作（取消 / 打开 / 移除） */
export const JobItem: React.FC<JobItemProps> = ({ job, onCancel, onOpen, onRemove }) => {
  const meta = STATUS_META[job.status];
  const Icon = meta.icon;
  const active = job.status === 'queued' || job.status === 'running';
  const elapsed = job.startedAt ? (job.finishedAt ? instantMs(job.finishedAt) : Date.now()) - instantMs(job.startedAt) : 0;
  // 任务组（D76）：各步一行一行列出来，进度写「完成 x / y 项」
  const steps = jobSteps(job);
  const waiting = steps.filter((s) => s.status === 'queued').length;
  const secondary =
    job.status === 'failed'
      ? jobErrorText(job)
      : active && steps.length > 0
        ? [`完成 ${job.current} / ${job.total} 项`, waiting > 0 ? `${waiting} 项等前面的做完` : null].filter(Boolean).join(' · ')
      : active
        ? [job.stage ?? meta.label, jobCount(job), job.startedAt ? `已用 ${formatDuration(elapsed)}` : null]
            .filter(Boolean)
            .join(' · ')
        : `${meta.label}${job.finishedAt ? ` · ${formatRelative(job.finishedAt)}` : ''}`;

  return (
    <div className="group flex items-start gap-2.5 rounded-md px-2 py-2 hover:bg-muted/50">
      <Icon className={cn('mt-0.5 size-4 shrink-0', meta.className)} />
      <div className="min-w-0 flex-1 space-y-1">
        <div className="truncate text-sm font-medium" title={job.title}>
          {job.title}
        </div>
        <div className={cn('line-clamp-2 text-xs', job.status === 'failed' ? 'text-destructive' : 'text-muted-foreground')}>{secondary}</div>
        {active && <Progress value={jobPercent(job)} className="h-1" aria-label={`${job.title} 进度`} />}
        <JobStepList job={job} />
      </div>
      <div className="flex shrink-0 items-center gap-1">
        {active ? (
          <Button variant="ghost" size="sm" className="h-7 px-2" onClick={() => onCancel(job)} disabled={job.stage === '正在停止…'}>
            停止
          </Button>
        ) : (
          <>
            {job.link && job.status !== 'failed' && (
              <Button variant="ghost" size="sm" className="h-7 px-2" onClick={() => onOpen(job)}>
                打开
              </Button>
            )}
            <Button variant="ghost" size="icon" className="size-7 opacity-0 group-hover:opacity-100 focus-visible:opacity-100" onClick={() => onRemove(job)} aria-label="从列表移除">
              <X className="size-3.5" />
            </Button>
          </>
        )}
      </div>
    </div>
  );
};
