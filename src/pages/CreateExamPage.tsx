import React from 'react';
import type { NavigateFn } from '@/navigation';

export interface CreateExamPageProps {
  copyFromExamId?: number;
  onNavigate: NavigateFn;
}

/** 新建试卷（编写中） */
export const CreateExamPage: React.FC<CreateExamPageProps> = () => <div className="p-8">新建试卷</div>;
