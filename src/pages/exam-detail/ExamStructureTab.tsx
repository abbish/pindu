import React, { useState } from 'react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import { ChevronDown, LayoutList, Loader2, Plus, Sparkles } from 'lucide-react';
import {
  AlertDialog,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card } from '@/components/ui/card';
import { EmptyState } from '@/components/EmptyState/EmptyState';
import { InlineError } from '@/components/InlineError';
import { useToast } from '@/components/Toast/ToastContainer';
import { cn } from '@/lib/utils';
import { examService } from '@/services/examService';
import { dropUnpairedBold } from '@/utils/markdownText';
import { formatExamDuration } from '@/utils/exam';
import { formatPoints } from '@/utils/examDisplay';
import { SKILL_LABEL, type ExamDetail, type ExamGroupDetail } from '@/types/exam';
import { AddQuestionSetDialog } from './AddQuestionSetDialog';
import { ExamGroupCard } from './ExamGroupCard';
import type { MaterialTitles } from './useMaterialTitles';

export interface ExamStructureTabProps {
  exam: ExamDetail;
  titles: MaterialTitles;
  /** 有规划 / 出题 / 样卷分析在跑（结构会被改）：不能重出、删除、加入 */
  busy: boolean;
  /** 改过结构后的试卷 */
  onChanged: (exam: ExamDetail) => void;
  /** 出 / 重出这几组 */
  onGenerate: (groupIds: number[]) => void;
  /** 还没有结构时：按出卷方向规划 */
  onPlan: () => void;
  onOpenPassage: (passageId: number, isClip: boolean) => void;
  onOpenBook: (bookId: number) => void;
}

/**
 * 「试卷结构」页签：对这场考试的理解（可折叠）→ 各部分与题组（出题状态、展开看题与答案、重出、删除）
 * → 加入已有的题组。
 */
export const ExamStructureTab: React.FC<ExamStructureTabProps> = ({ exam, titles, busy, onChanged, onGenerate, onPlan, onOpenPassage, onOpenBook }) => {
  /** 照原卷录入的试卷：内容来自原卷，不加别的题组、不规划；出题换成重录 */
  const transcribed = exam.origin === 'transcribed';
  const toast = useToast();
  const [understandingOpen, setUnderstandingOpen] = useState(exam.sections.length === 0);
  const [adding, setAdding] = useState(false);
  const [deleting, setDeleting] = useState<ExamGroupDetail | null>(null);
  const [deleteBusy, setDeleteBusy] = useState(false);
  const [deleteError, setDeleteError] = useState<string | null>(null);

  const removeGroup = async () => {
    if (!deleting?.id) return;
    setDeleteBusy(true);
    setDeleteError(null);
    const result = await examService.deleteGroup(deleting.id);
    setDeleteBusy(false);
    if (!result.success) {
      setDeleteError(result.error);
      return;
    }
    toast.showSuccess(`已删除「${deleting.typeName}」`);
    setDeleting(null);
    onChanged(result.data);
  };

  return (
    <div className="flex flex-col gap-4">
      {exam.understanding && (
        <Card className="gap-0 p-0">
          <button
            type="button"
            className="flex w-full items-center gap-2 px-5 py-3 text-left outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50"
            onClick={() => setUnderstandingOpen((o) => !o)}
            aria-expanded={understandingOpen}
          >
            <span className="text-sm font-semibold">对这场考试的理解</span>
            {exam.scale && <span className="text-xs text-muted-foreground">参考分：{exam.scale.label}</span>}
            <ChevronDown className={cn('ml-auto size-4 text-muted-foreground transition-transform', understandingOpen && 'rotate-180')} />
          </button>
          <div className={cn('relative border-t px-5 py-4', !understandingOpen && 'max-h-28 overflow-hidden')}>
            <div className="markdown-body text-sm select-text">
              <ReactMarkdown remarkPlugins={[remarkGfm]}>{dropUnpairedBold(exam.understanding)}</ReactMarkdown>
            </div>
            {!understandingOpen && <div className="pointer-events-none absolute inset-x-0 bottom-0 h-12 bg-linear-to-t from-card to-transparent" />}
          </div>
        </Card>
      )}

      <div className="flex min-h-8 items-center justify-between">
        <h2 className="text-base font-semibold">
          {exam.sections.length > 0 ? `${exam.sections.length} 个部分 · ${exam.groupCount} 组题` : '试卷结构'}
        </h2>
        {!transcribed && (
          <Button variant="outline" size="sm" onClick={() => setAdding(true)} disabled={busy}>
            <Plus />
            加入已有的题组
          </Button>
        )}
      </div>

      {exam.sections.length === 0 && transcribed ? (
        <EmptyState icon={<LayoutList />} title="还没有录入内容" />
      ) : exam.sections.length === 0 ? (
        <EmptyState icon={<LayoutList />} title="还没有试卷结构" description="按出卷方向规划，或加入已有的题组">
          <Button onClick={onPlan} disabled={busy}>
            <Sparkles />
            按出卷方向规划
          </Button>
        </EmptyState>
      ) : (
        exam.sections.map((section) => {
          const score = section.groups.reduce((sum, g) => sum + g.count * g.points, 0);
          const items = section.groups.reduce((sum, g) => sum + g.count, 0);
          const time = formatExamDuration(section.timeLimitSec);
          return (
            <Card key={section.id} className="gap-3 p-4">
              <div className="space-y-1 px-1">
                <div className="flex flex-wrap items-center gap-2">
                  <Badge variant="outline">{SKILL_LABEL[section.skill]}</Badge>
                  <h3 className="text-sm font-semibold">{section.title}</h3>
                  <span className="text-xs text-muted-foreground tabular-nums">
                    {[`${items} 题`, `${formatPoints(score)} 分`, time ? `限时 ${time}` : ''].filter(Boolean).join(' · ')}
                  </span>
                </div>
                {section.instructions && <p className="text-xs text-muted-foreground select-text">{section.instructions}</p>}
              </div>
              <div className="flex flex-col gap-2">
                {section.groups.map((group, i) => (
                  <ExamGroupCard
                    key={group.id ?? i}
                    group={group}
                    titles={titles}
                    busy={busy}
                    transcribed={transcribed}
                    onOpenPassage={onOpenPassage}
                    onOpenBook={onOpenBook}
                    onGenerate={() => group.id && onGenerate([group.id])}
                    onDelete={() => {
                      setDeleteError(null);
                      setDeleting(group);
                    }}
                  />
                ))}
              </div>
            </Card>
          );
        })
      )}

      <AddQuestionSetDialog
        exam={exam}
        open={adding}
        onOpenChange={setAdding}
        onAdded={(next, name) => {
          toast.showSuccess(`已加入「${name}」`);
          onChanged(next);
        }}
      />

      <AlertDialog open={deleting !== null} onOpenChange={(o) => !o && !deleteBusy && setDeleting(null)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>删除「{deleting?.typeName}」这一组？</AlertDialogTitle>
            <AlertDialogDescription>这一组的 {deleting?.items.length ?? 0} 道题会从试卷里删掉；部分里没有题了会连同部分一起删掉。用到的短文不受影响。</AlertDialogDescription>
          </AlertDialogHeader>
          {deleteError && <InlineError title="无法删除这一组">{deleteError}</InlineError>}
          <AlertDialogFooter>
            <AlertDialogCancel disabled={deleteBusy}>取消</AlertDialogCancel>
            <Button variant="destructive" onClick={() => void removeGroup()} disabled={deleteBusy}>
              {deleteBusy && <Loader2 className="animate-spin" />}
              删除这一组
            </Button>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
};
