/** 试卷库的纯函数：列表上的状态与摘要文案（试卷的类型见 types/exam.ts） */
import type { ExamSummary } from '@/types/exam';

/** 试卷的后台任务：规划、出题、分析样卷、照原卷录入（link 参数里有 examId） */
export const EXAM_JOB_KINDS = ['exam_plan', 'exam_generate', 'exam_analyze', 'exam_transcribe'];

/** 时长：「2 小时 45 分」「40 分钟」；没有限时为空串 */
export function formatExamDuration(seconds: number | null | undefined): string {
  if (!seconds || seconds <= 0) return '';
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes} 分钟`;
  const h = Math.floor(minutes / 60);
  const m = minutes % 60;
  return m === 0 ? `${h} 小时` : `${h} 小时 ${m} 分`;
}

/** 分数去掉多余的小数：12、12.5 */
export function formatScore(value: number): string {
  return Number.isInteger(value) ? String(value) : String(Math.round(value * 100) / 100);
}

/** 卡片与页头的一行摘要：「3 个部分 · 40 题 · 总分 100 · 2 小时」；还没有结构时说明 */
export function examFacts(e: Pick<ExamSummary, 'sectionCount' | 'itemCount' | 'totalScore' | 'timeLimitSec'>): string {
  if (e.sectionCount === 0) return '还没有结构';
  const parts = [`${e.sectionCount} 个部分`, `${e.itemCount} 题`, `总分 ${formatScore(e.totalScore)}`];
  const time = formatExamDuration(e.timeLimitSec);
  if (time) parts.push(time);
  return parts.join(' · ');
}

/** 状态：可以考 / 还有 N 组没出题（录入的试卷：没录好）/ 还没有结构 */
export function examStatusText(e: Pick<ExamSummary, 'status' | 'pendingGroups' | 'sectionCount' | 'origin'>): string {
  if (e.status === 'ready') return '可以考';
  const transcribed = e.origin === 'transcribed';
  if (e.sectionCount === 0) return transcribed ? '录入中' : '待规划';
  if (transcribed) return e.pendingGroups > 0 ? `还有 ${e.pendingGroups} 组没录好` : '待录入';
  return e.pendingGroups > 0 ? `还有 ${e.pendingGroups} 组没出题` : '待出题';
}
