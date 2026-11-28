import React, { useEffect, useRef } from 'react';
import { Sheet, SheetContent, SheetHeader, SheetTitle } from '@/components/ui/sheet';

export interface SourceSheetProps {
  /** 原卷页面：页码 → 图片地址 */
  pages: Map<number, string>;
  /** 打开并翻到这一页；为空关闭 */
  page: number | null;
  /** 录入时的说明（没录的讲义、看不清的地方、哪些答案是 AI 给的）：对照原卷时看，不放在卷面上 */
  notes?: string[];
  onClose: () => void;
}

/** 原卷（照原卷录入）：右侧抽屉里逐页看原卷，边看边对照卷面核对；上面是录入时的说明 */
export const SourceSheet: React.FC<SourceSheetProps> = ({ pages, page, notes = [], onClose }) => {
  const refs = useRef(new Map<number, HTMLDivElement>());
  useEffect(() => {
    if (page == null) return;
    const t = window.setTimeout(() => refs.current.get(page)?.scrollIntoView({ block: 'start' }), 50);
    return () => window.clearTimeout(t);
  }, [page]);
  const list = [...pages.entries()].sort((a, b) => a[0] - b[0]);
  return (
    <Sheet open={page != null} onOpenChange={(o) => !o && onClose()}>
      <SheetContent side="right" className="w-[52vw] gap-0 sm:max-w-none">
        <SheetHeader className="border-b">
          <SheetTitle>原卷</SheetTitle>
        </SheetHeader>
        <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto p-4">
          {notes.length > 0 && (
            <ul className="flex list-disc flex-col gap-1 rounded-md bg-muted/50 py-2 pr-3 pl-7 text-sm text-muted-foreground select-text">
              {notes.map((n, i) => (
                <li key={i}>{n}</li>
              ))}
            </ul>
          )}
          {list.map(([n, url]) => (
            <div key={n} ref={(el) => void (el ? refs.current.set(n, el) : refs.current.delete(n))} className="flex scroll-mt-4 flex-col gap-1.5">
              <div className="text-xs text-muted-foreground select-none">第 {n} 页</div>
              <img src={url} alt={`原卷第 ${n} 页`} className="w-full rounded-md border bg-white" draggable={false} />
            </div>
          ))}
        </div>
      </SheetContent>
    </Sheet>
  );
};
