import React, { useEffect, useState } from 'react';
import { Loader2, X } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Textarea } from '@/components/ui/textarea';
import { InlineError } from '@/components/InlineError';
import { examService } from '@/services/examService';
import type { ExamDetail, ExamGroupDetail, Figure } from '@/types/exam';
import { ExamFigure } from '../exam-practice/ExamFigure';
import { FigurePicker } from './FigurePicker';

export interface GroupEditDialogProps {
  /** listening：听力部分的题组 */
  target: { group: ExamGroupDetail; listening: boolean } | null;
  /** 照原卷录入：可以补听力原文、框插图 */
  transcribed: boolean;
  sourcePages: Map<number, string>;
  onClose: () => void;
  onSaved: (exam: ExamDetail) => void;
}

/**
 * 编辑题组（不动题目）：题型名称、作答说明、每题分值；照原卷录入的听力题组缺原文时可以贴进来，
 * 插图可以去掉或在原卷上重新框（同一个弹窗里切换成框选视图）
 */
export const GroupEditDialog: React.FC<GroupEditDialogProps> = ({ target, transcribed, sourcePages, onClose, onSaved }) => {
  const [typeName, setTypeName] = useState('');
  const [instructions, setInstructions] = useState('');
  const [points, setPoints] = useState('');
  const [script, setScript] = useState('');
  const [figures, setFigures] = useState<Figure[]>([]);
  const [picking, setPicking] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!target) return;
    setTypeName(target.group.typeName);
    setInstructions(target.group.instructions);
    setPoints(String(target.group.points));
    setScript('');
    setFigures(target.group.figures);
    setPicking(false);
    setError(null);
  }, [target]);

  if (!target) return null;
  const { group, listening } = target;
  // 录入时原卷上没找到听力原文的组：材料还是占位
  const needsScript = transcribed && listening && group.material.source === 'new_passage';

  const save = async () => {
    const p = Number(points);
    if (!Number.isFinite(p) || p <= 0) return setError('每题分值要大于 0');
    setSaving(true);
    setError(null);
    const result = await examService.updateGroup({
      groupId: group.id ?? 0,
      typeName: typeName.trim(),
      instructions: instructions.trim(),
      points: p,
      script: needsScript && script.trim() ? script : null,
      figures: transcribed ? figures : null,
    });
    setSaving(false);
    if (!result.success) return setError(result.error);
    onSaved(result.data);
  };

  return (
    <Dialog open onOpenChange={(o) => !o && !saving && onClose()}>
      <DialogContent className={picking ? 'flex h-[85vh] flex-col sm:max-w-4xl' : 'flex max-h-[85vh] flex-col sm:max-w-2xl'}>
        <DialogHeader>
          <DialogTitle>{picking ? '框选插图' : '编辑题组'}</DialogTitle>
        </DialogHeader>
        {picking ? (
          <FigurePicker
            pages={sourcePages}
            initial={null}
            onCancel={() => setPicking(false)}
            onPick={(f) => {
              setFigures((list) => [...list, f]);
              setPicking(false);
            }}
          />
        ) : (
          <>
            <div className="-mx-6 flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto px-6">
              <div className="grid grid-cols-[minmax(0,1fr)_8rem] gap-4">
                <div className="grid gap-2">
                  <Label htmlFor="group-name">题型名称</Label>
                  <Input id="group-name" value={typeName} onChange={(e) => setTypeName(e.target.value)} maxLength={40} />
                </div>
                <div className="grid gap-2">
                  <Label htmlFor="group-points">每题分值</Label>
                  <Input id="group-points" type="number" min={0.5} step={0.5} value={points} onChange={(e) => setPoints(e.target.value)} />
                </div>
              </div>
              <div className="grid gap-2">
                <Label htmlFor="group-instructions">作答说明</Label>
                <Textarea id="group-instructions" rows={3} value={instructions} onChange={(e) => setInstructions(e.target.value)} />
              </div>
              {needsScript && (
                <div className="grid gap-2">
                  <Label htmlFor="group-script">听力原文</Label>
                  <Textarea id="group-script" rows={6} value={script} onChange={(e) => setScript(e.target.value)} placeholder="例如：A: Can I help you? B: Yes, I want a scarf." />
                </div>
              )}
              {transcribed && sourcePages.size > 0 && (
                <div className="grid gap-2">
                  <Label>插图</Label>
                  {figures.length > 0 && (
                    <div className="flex flex-wrap gap-3">
                      {figures.map((f, i) => (
                        <div key={i} className="relative">
                          <ExamFigure figure={f} />
                          <Button type="button" variant="secondary" size="icon-sm" className="absolute top-1 right-1" aria-label="去掉这张插图" onClick={() => setFigures((list) => list.filter((_, k) => k !== i))}>
                            <X />
                          </Button>
                        </div>
                      ))}
                    </div>
                  )}
                  <Button type="button" variant="outline" size="sm" className="self-start" onClick={() => setPicking(true)}>
                    框选插图…
                  </Button>
                </div>
              )}
              {error && <InlineError title="无法保存">{error}</InlineError>}
            </div>
            <DialogFooter>
              <Button variant="outline" onClick={onClose} disabled={saving}>
                取消
              </Button>
              <Button onClick={() => void save()} disabled={saving}>
                {saving && <Loader2 className="animate-spin" />}
                保存
              </Button>
            </DialogFooter>
          </>
        )}
      </DialogContent>
    </Dialog>
  );
};
