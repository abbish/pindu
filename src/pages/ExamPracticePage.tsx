import React, { useCallback, useEffect, useRef, useState } from 'react';
import { Loader2 } from 'lucide-react';
import { PracticeFrame } from '@/components/PracticeFrame';
import { PageError } from '@/components/PageError';
import { useToast } from '@/components/Toast/ToastContainer';
import { examService } from '@/services/examService';
import { notifyGrowthChanged } from '@/utils/badges';
import type { ExamAttempt, ExamPaper } from '@/types/exam';
import type { NavigateFn, PassagePracticeReturn } from '@/navigation';
import { ExamAnswering } from './exam-practice/ExamAnswering';
import { ExamReport } from './exam-practice/ExamReport';
import { ExamSourceContext, useExamSourcePages } from './exam-practice/ExamFigure';

export interface ExamPracticePageProps {
  /** 开始 / 接着考这份试卷 */
  examId?: number;
  /** 打开一次作答：没交卷的接着考，交过的看成绩报告 */
  attemptId?: number;
  /** 计划里的这场模拟考试 */
  planId?: number;
  /** 考完 / 退出回到哪里（默认试卷详情） */
  returnTo?: PassagePracticeReturn;
  onNavigate: NavigateFn;
}

/**
 * 模拟考试（整窗）：作答（一张卷子从头滚到尾，整张卷子计时，逐题自动保存）→ 交卷 → 评分 → 成绩报告（同一页）。
 * 打开没交卷的作答时接着考；打开交过的作答直接看报告。
 */
export const ExamPracticePage: React.FC<ExamPracticePageProps> = ({ examId, attemptId, planId, returnTo, onNavigate }) => {
  const toast = useToast();
  const [paper, setPaper] = useState<ExamPaper | null>(null);
  const [paperError, setPaperError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState<ExamAttempt | null>(null);
  const [loadError, setLoadError] = useState<{ title: string; message: string } | null>(null);
  const loadSeq = useRef(0);

  const load = useCallback(async () => {
    const seq = ++loadSeq.current;
    const stale = () => seq !== loadSeq.current;
    setLoadError(null);
    setAttempt(null);
    setPaperError(null);
    if (attemptId) {
      const a = await examService.getAttempt(attemptId);
      if (stale()) return;
      if (!a.success) return setLoadError({ title: '无法打开这次考试', message: a.error });
      const p = await examService.getPaper(a.data.examId);
      if (stale()) return;
      if (p.success) setPaper(p.data);
      // 没交卷的要接着答，必须有试卷；交过的没有试卷也能看成绩
      else if (a.data.status === 'in_progress') return setLoadError({ title: '无法打开这份试卷', message: p.error });
      else setPaperError(p.error);
      setAttempt(a.data);
      return;
    }
    if (!examId) return setLoadError({ title: '无法开始考试', message: '没有指定试卷' });
    const p = await examService.getPaper(examId);
    if (stale()) return;
    if (!p.success) return setLoadError({ title: '无法开始考试', message: p.error });
    const a = await examService.startAttempt(examId, planId ?? null);
    if (stale()) return;
    if (!a.success) return setLoadError({ title: '无法开始考试', message: a.error });
    setPaper(p.data);
    setAttempt(a.data);
  }, [attemptId, examId, planId]);

  useEffect(() => {
    void load();
  }, [load]);

  // 交了卷、写作 / 口语评完出分：通知徽章庆祝与首页成长重新读（只在这一页上发生的变化，打开时已经交过的不算）
  const lastStatus = useRef<{ id: number; status: ExamAttempt['status'] } | null>(null);
  useEffect(() => {
    if (!attempt) return;
    const before = lastStatus.current;
    lastStatus.current = { id: attempt.id, status: attempt.status };
    if (!before || before.id !== attempt.id || before.status === attempt.status) return;
    if (attempt.status !== 'in_progress') notifyGrowthChanged();
  }, [attempt]);

  const targetExamId = attempt?.examId ?? examId;
  // 照原卷录入的插图：卷子里有插图时才读原卷页面
  const hasFigures = !!paper?.sections.some((s) => s.groups.some((g) => g.figures.length > 0 || g.items.some((i) => i.figure)));
  const sourcePages = useExamSourcePages(targetExamId, hasFigures);
  const backToPlan = returnTo === 'plan-detail' && planId != null;
  const back = () => {
    if (backToPlan) return onNavigate('plan-detail', { planId });
    if (returnTo === 'home') return onNavigate('home');
    if (returnTo === 'calendar') return onNavigate('calendar');
    if (targetExamId != null) return onNavigate('exam-detail', { examId: targetExamId, tab: attempt && attempt.status !== 'in_progress' ? 'records' : undefined });
    return onNavigate('exams');
  };
  const backLabel = backToPlan ? '返回计划' : returnTo === 'home' ? '返回首页' : returnTo === 'calendar' ? '返回日历' : '返回试卷';

  /** 再考一次：开一次新的作答（试卷改过时重新读一遍） */
  const retake = async () => {
    if (targetExamId == null) return;
    const p = await examService.getPaper(targetExamId);
    if (!p.success) return toast.showError('无法开始考试', p.error);
    const a = await examService.startAttempt(targetExamId, attempt?.planId ?? planId ?? null);
    if (!a.success) return toast.showError('无法开始考试', a.error);
    setPaper(p.data);
    setPaperError(null);
    setAttempt(a.data);
  };

  if (loadError || !attempt) {
    return (
      <PracticeFrame onExit={back} exitLabel={backLabel}>
        {loadError ? (
          <div className="mx-auto w-full max-w-2xl px-8 py-10">
            <PageError title={loadError.title} message={loadError.message} onRetry={() => void load()} back={{ label: backLabel, onClick: back }} />
          </div>
        ) : (
          <div className="flex h-full items-center justify-center text-muted-foreground" role="status">
            <Loader2 className="mr-2 size-5 animate-spin" />
            正在打开…
          </div>
        )}
      </PracticeFrame>
    );
  }

  return (
    <ExamSourceContext.Provider value={sourcePages}>
      {attempt.status === 'in_progress' && paper ? (
        <ExamAnswering key={attempt.id} paper={paper} attempt={attempt} onSubmitted={setAttempt} onExit={back} exitLabel={backLabel} />
      ) : (
        <ExamReport key={attempt.id} paper={paper} paperError={paperError} attempt={attempt} onAttemptChange={setAttempt} onRetake={retake} onBack={back} backLabel={backLabel} />
      )}
    </ExamSourceContext.Provider>
  );
};
