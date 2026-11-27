/** 后台任务（对应 src-tauri/src/jobs.rs 的 Job，camelCase） */

export type JobStatus = 'queued' | 'running' | 'succeeded' | 'failed' | 'cancelled';

/** 任务属于哪个模块（侧边栏一级页面键），菜单上显示这个模块进行中的任务 */
export type JobModule = 'wordbooks' | 'passages' | 'videos' | 'plans' | 'exams';

/** 「打开」结果时跳转的页面（navigation.ts 的页面键与参数） */
export interface JobLink {
  page: string;
  params: unknown;
}

export interface Job {
  id: string;
  /** 任务类型，如 word_analysis、plan_ordering */
  kind: string;
  /** 属于哪个模块；没有时只在任务页显示 */
  module: JobModule | null;
  title: string;
  status: JobStatus;
  /** 当前阶段的说明 */
  stage: string | null;
  current: number;
  /** 0 表示进度不确定 */
  total: number;
  /** 离开发起页面后继续（结果由后端写库）；false 的任务结果只给发起页面用 */
  detached: boolean;
  link: JobLink | null;
  /** 运行中的细节（形状由任务类型决定） */
  detail: unknown;
  /** 任务产出（形状由任务类型决定） */
  result: unknown;
  /** 失败原因，形状同 IPC 错误 */
  error: { code: string; message: string } | null;
  createdAt: string;
  startedAt: string | null;
  finishedAt: string | null;
  /** 所属任务组（D76）：子任务收在组任务里，不单独列出 */
  parent?: string | null;
}

/** 任务组里的一步（组任务的 detail.steps） */
export interface JobStep {
  id: string;
  kind: string;
  title: string;
  status: JobStatus;
  stage: string | null;
}

/** 组任务的各步；不是组任务时为空 */
export function jobSteps(job: Job): JobStep[] {
  const steps = (job.detail as { steps?: JobStep[] } | null)?.steps;
  return Array.isArray(steps) ? steps : [];
}

/** 列表里显示的任务：子任务收在组任务里 */
export function topLevelJobs(jobs: Job[]): Job[] {
  return jobs.filter((j) => !j.parent);
}

export const isJobActive = (job: Pick<Job, 'status'>) => job.status === 'queued' || job.status === 'running';
