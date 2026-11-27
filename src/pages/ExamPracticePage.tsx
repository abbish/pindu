import React from 'react';
import type { NavigateFn, PassagePracticeReturn } from '@/navigation';

export interface ExamPracticePageProps {
  examId?: number;
  attemptId?: number;
  planId?: number;
  returnTo?: PassagePracticeReturn;
  onNavigate: NavigateFn;
}

/** 模拟考试（编写中） */
export const ExamPracticePage: React.FC<ExamPracticePageProps> = () => <div className="p-8">模拟考试</div>;
