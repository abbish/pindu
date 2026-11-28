import React, { useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import type { Figure } from '@/types/exam';

export interface FigurePickerProps {
  /** 原卷页面：页码 → 图片地址 */
  pages: Map<number, string>;
  /** 原来的插图（打开时显示它的方框、翻到它那一页） */
  initial: Figure | null;
  onCancel: () => void;
  onPick: (figure: Figure) => void;
}

type Rect = [number, number, number, number];

const clamp = (v: number) => Math.min(1, Math.max(0, v));

/**
 * 在原卷页面上框选插图（弹窗里的一个视图，不另开弹窗）：选页 → 在页面上按住拖出方框 → 用这块。
 * 方框记成页面内的相对位置（0–1），显示时从页面图里裁出来
 */
export const FigurePicker: React.FC<FigurePickerProps> = ({ pages, initial, onCancel, onPick }) => {
  const pageList = [...pages.keys()].sort((a, b) => a - b);
  const [page, setPage] = useState(initial?.page ?? pageList[0] ?? 1);
  const [rect, setRect] = useState<Rect | null>(initial && initial.page === page ? initial.rect : null);
  const [start, setStart] = useState<[number, number] | null>(null);
  const box = useRef<HTMLDivElement>(null);

  const pointOf = (e: React.PointerEvent): [number, number] => {
    const r = box.current!.getBoundingClientRect();
    return [clamp((e.clientX - r.left) / r.width), clamp((e.clientY - r.top) / r.height)];
  };
  const onDown = (e: React.PointerEvent) => {
    e.currentTarget.setPointerCapture(e.pointerId);
    const p = pointOf(e);
    setStart(p);
    setRect([p[0], p[1], p[0], p[1]]);
  };
  const onMove = (e: React.PointerEvent) => {
    if (!start) return;
    const [x, y] = pointOf(e);
    setRect([Math.min(start[0], x), Math.min(start[1], y), Math.max(start[0], x), Math.max(start[1], y)]);
  };
  const onUp = () => setStart(null);
  const usable = rect != null && rect[2] - rect[0] > 0.01 && rect[3] - rect[1] > 0.01;

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      <div className="flex items-center gap-2">
        <Select
          value={String(page)}
          onValueChange={(v) => {
            setPage(Number(v));
            setRect(initial && initial.page === Number(v) ? initial.rect : null);
          }}
        >
          <SelectTrigger className="w-32" aria-label="原卷页码">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {pageList.map((n) => (
              <SelectItem key={n} value={String(n)}>
                第 {n} 页
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <span className="text-sm text-muted-foreground select-none">在页面上拖出插图的范围</span>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto rounded-md border bg-muted/30">
        <div ref={box} className="relative cursor-crosshair touch-none select-none" onPointerDown={onDown} onPointerMove={onMove} onPointerUp={onUp}>
          <img src={pages.get(page)} alt={`原卷第 ${page} 页`} className="block w-full" draggable={false} />
          {rect && (
            <div
              className="pointer-events-none absolute border-2 border-primary bg-primary/10"
              style={{ left: `${rect[0] * 100}%`, top: `${rect[1] * 100}%`, width: `${(rect[2] - rect[0]) * 100}%`, height: `${(rect[3] - rect[1]) * 100}%` }}
            />
          )}
        </div>
      </div>
      <div className="flex justify-end gap-2">
        <Button variant="outline" onClick={onCancel}>
          取消
        </Button>
        <Button disabled={!usable} onClick={() => rect && onPick({ page, rect: rect.map((v) => Math.round(v * 1000) / 1000) as Rect })}>
          用这块
        </Button>
      </div>
    </div>
  );
};
