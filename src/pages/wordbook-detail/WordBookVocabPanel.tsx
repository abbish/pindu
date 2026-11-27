import React, { useCallback, useEffect, useState } from 'react';
import { Loader2, Sparkles } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { QuestionSetDialog } from '@/components/QuestionSetDialog';
import { QuestionSetList } from '@/components/QuestionSets';
import { PracticeRecordsDialog, PracticeStatsCard } from '@/components/PracticeHistory';
import { jobErrorText } from '@/components/Jobs';
import { useToast } from '@/components/Toast/ToastContainer';
import { useJobs, useOnJobFinished } from '@/hooks/useJobs';
import { passageService } from '@/services/passageService';
import { isJobActive, type Job } from '@/types/job';
import type { WordBookPractice } from '@/types/passage';
import type { NavigateFn } from '@/navigation';

export interface WordBookVocabPanelProps {
  bookId: number;
  /** 词汇本里的词数（没有词时不能出题） */
  wordCount: number;
  onNavigate?: NavigateFn;
  /** 题组数（页签上显示） */
  onCountChange?: (count: number) => void;
}

/** 这个词汇本的出题任务（任务链接到词汇本，带着练习载体的编号） */
const isBookJob = (job: Job, bookId: number) => job.kind === 'question_set' && job.link?.page === 'wordbook-detail' && (job.link.params as { id?: number } | null)?.id === bookId;

/**
 * 词汇本的「词汇理解」页签（D69）：和短文一样生成题组、自由练习；题组挂在词汇本的练习载体上，
 * 出题时用词汇本的词与例句（一次最多 40 个词，没练过的优先）。
 */
export const WordBookVocabPanel: React.FC<WordBookVocabPanelProps> = ({ bookId, wordCount, onNavigate, onCountChange }) => {
  const toast = useToast();
  const [practice, setPractice] = useState<WordBookPractice | null>(null);
  const [dialogPassage, setDialogPassage] = useState<number | null>(null);
  const [preparing, setPreparing] = useState(false);
  const [recordsOpen, setRecordsOpen] = useState(false);
  const jobs = useJobs();
  const pending = jobs.filter((j) => isBookJob(j, bookId) && isJobActive(j));

  const load = useCallback(async () => {
    const result = await passageService.getWordBookPractice(bookId);
    if (result.success) {
      setPractice(result.data);
      onCountChange?.(result.data.sets.length);
    } else {
      toast.showError('无法加载词汇理解题组', result.error);
    }
  }, [bookId, onCountChange, toast]);

  useEffect(() => {
    void load();
  }, [load]);

  useOnJobFinished((job) => {
    if (!isBookJob(job, bookId)) return;
    if (job.status === 'succeeded') {
      const r = job.result as { name?: string; count?: number } | null;
      toast.showSuccess(`已生成「${r?.name ?? '题组'}」`, `共 ${r?.count ?? 0} 题`);
      void load();
    } else if (job.status === 'failed') {
      toast.showError('无法生成题组', jobErrorText(job));
    }
  });

  /** 出题前先准备练习载体（第一次出题时建） */
  const openGenerate = async () => {
    setPreparing(true);
    const result = await passageService.prepareWordBookPractice(bookId);
    setPreparing(false);
    if (result.success) setDialogPassage(result.data);
    else toast.showError('无法生成题组', result.error);
  };

  const sets = practice?.sets ?? [];
  return (
    <div className="flex flex-col gap-3">
      {(sets.length > 0 || pending.length > 0) && (
        // 列表头：左边是有几套，右边是生成（不让按钮单独占一行）
        <div className="flex items-center justify-between gap-2">
          <span className="text-sm text-muted-foreground tabular-nums">{sets.length} 套题组{pending.length > 0 ? ` · ${pending.length} 套正在生成` : ''}</span>
          <Button variant="outline" onClick={() => void openGenerate()} disabled={preparing || wordCount === 0}>
            {preparing ? <Loader2 className="animate-spin" /> : <Sparkles />}
            生成题组
          </Button>
        </div>
      )}
      <PracticeStatsCard query={{ wordBookId: bookId }} refreshKey={practice} onOpenRecords={() => setRecordsOpen(true)} />
      <PracticeRecordsDialog open={recordsOpen} onOpenChange={setRecordsOpen} title="词汇理解的练习记录" query={{ wordBookId: bookId }} onNavigate={onNavigate} />
      <QuestionSetList
        mode="vocab"
        sets={sets}
        pending={pending}
        emptyTitle="还没有词汇理解题组"
        emptyDescription={wordCount === 0 ? '先给词汇本加上词' : preparing ? '正在准备…' : '全英文练习这些词的意思，交卷后再看中文'}
        onGenerate={() => void openGenerate()}
        onStart={(setId) => onNavigate?.('passage-practice', { setId, mode: 'vocab' })}
        onChanged={() => void load()}
        onNavigate={onNavigate}
      />
      {dialogPassage !== null && (
        <QuestionSetDialog
          isOpen
          onClose={() => setDialogPassage(null)}
          passageId={dialogPassage}
          level="b1"
          mode="vocab"
          lockMode
          existingSets={{ reading: 0, listening: 0, vocab: sets.length + pending.length }}
          vocabReady={wordCount > 0}
          onStarted={() => setDialogPassage(null)}
        />
      )}
    </div>
  );
};
