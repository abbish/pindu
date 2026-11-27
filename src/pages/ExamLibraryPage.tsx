import React from 'react';
import type { NavigateFn } from '@/navigation';

export interface ExamLibraryPageProps {
  /** 标签页里嵌入：只看这个标签的试卷 */
  tagId?: number;
  onNavigate: NavigateFn;
}

/** 试卷库（编写中） */
export const ExamLibraryPage: React.FC<ExamLibraryPageProps> = () => <div className="p-8">试卷库</div>;
