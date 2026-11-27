import React from 'react';
import type { ExamDetailTab, NavigateFn } from '@/navigation';

export interface ExamDetailPageProps {
  examId: number;
  tab?: ExamDetailTab;
  onNavigate: NavigateFn;
}

/** 试卷详情（编写中） */
export const ExamDetailPage: React.FC<ExamDetailPageProps> = ({ examId }) => <div className="p-8">试卷 {examId}</div>;
