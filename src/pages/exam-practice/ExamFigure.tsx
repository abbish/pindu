import React, { createContext, useContext, useEffect, useState } from 'react';
import { examService } from '@/services/examService';
import { cn } from '@/lib/utils';
import type { Figure } from '@/types/exam';

/** 照原卷录入的原卷页面：页码 → 图片地址（试卷详情、考试、成绩报告共用，D91） */
export const ExamSourceContext = createContext<Map<number, string>>(new Map());

/** 读一份试卷的原卷页面地址；不是录入的试卷为空 */
export function useExamSourcePages(examId: number | null | undefined, enabled = true): Map<number, string> {
  const [pages, setPages] = useState<Map<number, string>>(new Map());
  useEffect(() => {
    if (!examId || !enabled) return;
    let alive = true;
    void examService.getSource(examId).then((r) => {
      if (!alive || !r.success) return;
      setPages(new Map(r.data.pages.filter((p) => p.url).map((p) => [p.n, p.url as string])));
    });
    return () => {
      alive = false;
    };
  }, [examId, enabled]);
  return pages;
}

/** 插图最宽显示多少（原卷照片很大，裁出来的一块也可能很宽） */
const MAX_WIDTH = 480;

/**
 * 原卷上的一块插图：从页面图里裁出 `rect`（页面内的相对方框）那一块显示，不另存小图。
 * 原卷页面读不到时不显示
 */
export const ExamFigure: React.FC<{ figure: Figure; className?: string }> = ({ figure, className }) => {
  const pages = useContext(ExamSourceContext);
  const url = pages.get(figure.page);
  const [size, setSize] = useState<{ w: number; h: number } | null>(null);
  if (!url) return null;
  const [x0, y0, x1, y1] = figure.rect;
  const fw = Math.max(0.01, x1 - x0);
  const fh = Math.max(0.01, y1 - y0);
  return (
    <div
      className={cn('relative max-w-full overflow-hidden rounded-md border bg-white', className)}
      style={size ? { width: Math.min(fw * size.w, MAX_WIDTH), aspectRatio: `${fw * size.w} / ${fh * size.h}` } : { width: 1, height: 1 }}
    >
      <img
        src={url}
        alt="插图"
        draggable={false}
        onLoad={(e) => setSize({ w: e.currentTarget.naturalWidth, h: e.currentTarget.naturalHeight })}
        className="absolute max-w-none select-none"
        style={{ width: `${100 / fw}%`, left: `${(-x0 / fw) * 100}%`, top: `${(-y0 / fh) * 100}%` }}
      />
    </div>
  );
};

/** 一组插图 */
export const ExamFigures: React.FC<{ figures: Figure[] | null | undefined }> = ({ figures }) =>
  figures && figures.length > 0 ? (
    <div className="flex flex-wrap gap-3">
      {figures.map((f, i) => (
        <ExamFigure key={i} figure={f} />
      ))}
    </div>
  ) : null;
