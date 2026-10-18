/** 练习结果的等级（各种练习的结果卡片共用，D80）：按正确率给 A+ / A / B / C / D */
export interface PracticeGrade {
  level: string;
  /** 等级的意思（只在悬停提示里） */
  description: string;
  className: string;
}

export function gradeOf(percent: number): PracticeGrade {
  if (percent >= 95) return { level: 'A+', description: '优秀', className: 'bg-success-soft text-success' };
  if (percent >= 90) return { level: 'A', description: '良好', className: 'bg-success-soft text-success' };
  if (percent >= 80) return { level: 'B', description: '中等', className: 'bg-warning-soft text-warning' };
  if (percent >= 70) return { level: 'C', description: '及格', className: 'bg-destructive/10 text-destructive' };
  return { level: 'D', description: '需要加强', className: 'bg-destructive/15 text-destructive' };
}

/** 做题的正确率：客观题答对的 + 开放题得分，占全部分数的比例（开放题还没评分时只算客观题） */
export function attemptPercent(a: { objectiveCorrect: number; objectiveTotal: number; openScore?: number | null; openTotal?: number | null }): number {
  const open = a.openScore != null && a.openTotal ? { got: a.openScore, total: a.openTotal } : { got: 0, total: 0 };
  const total = a.objectiveTotal + open.total;
  return total > 0 ? ((a.objectiveCorrect + open.got) / total) * 100 : 100;
}
