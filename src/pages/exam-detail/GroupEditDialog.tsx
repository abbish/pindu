import React, { useEffect, useState } from 'react';
import { Loader2, X } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Textarea } from '@/components/ui/textarea';
import { InlineError } from '@/components/InlineError';
import { examService } from '@/services/examService';
import type { ExamDetail, ExamGroupDetail, Figure, GroupParams } from '@/types/exam';
import { parseMatchBank, splitList } from '@/utils/examDisplay';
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
  // 参数里能改的文字：填空的版式与词库、共用选项、配对的选项列（每行「A. 内容」）
  const [layout, setLayout] = useState('');
  const [wordBank, setWordBank] = useState('');
  const [sharedOptions, setSharedOptions] = useState('');
  const [matchBank, setMatchBank] = useState('');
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
    const p = target.group.params;
    setLayout(p.prototype === 'fill' ? (p.layout ?? '') : '');
    setWordBank(p.prototype === 'fill' ? p.bank.join(' / ') : '');
    setSharedOptions(p.prototype === 'select' ? p.options.join(' / ') : '');
    setMatchBank(p.prototype === 'match' ? p.bank.map((b) => `${b.key}. ${b.text}`).join('\n') : '');
    setPicking(false);
    setError(null);
  }, [target]);

  if (!target) return null;
  const { group, listening } = target;
  // 录入时原卷上没找到听力原文的组：材料还是占位
  const needsScript = transcribed && listening && group.material.source === 'new_passage';

  const params = group.params;
  const hasLayout = params.prototype === 'fill' && params.layout != null;
  const hasSharedOptions = params.prototype === 'select' && params.options.length > 0;

  const editedParams = (): GroupParams | string => {
    switch (params.prototype) {
      case 'fill':
        return { ...params, layout: hasLayout ? layout.trim() : params.layout, bank: splitList(wordBank) };
      case 'select':
        return hasSharedOptions ? { ...params, options: splitList(sharedOptions) } : params;
      case 'match': {
        const bank = parseMatchBank(matchBank);
        return bank ? { ...params, bank } : '选项列每行写成「A. 内容」';
      }
      default:
        return params;
    }
  };

  const save = async () => {
    const p = Number(points);
    if (!Number.isFinite(p) || p <= 0) return setError('每题分值要大于 0');
    const nextParams = editedParams();
    if (typeof nextParams === 'string') return setError(nextParams);
    setSaving(true);
    setError(null);
    const result = await examService.updateGroup({
      groupId: group.id ?? 0,
      typeName: typeName.trim(),
      instructions: instructions.trim(),
      points: p,
      script: needsScript && script.trim() ? script : null,
      figures: transcribed ? figures : null,
      params: nextParams,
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
              {params.prototype === 'match' && (
                <div className="grid gap-2">
                  <Label htmlFor="group-match-bank">选项列</Label>
                  <Textarea id="group-match-bank" rows={Math.min(8, Math.max(3, params.bank.length))} value={matchBank} onChange={(e) => setMatchBank(e.target.value)} placeholder="A. 内容" />
                </div>
              )}
              {hasSharedOptions && (
                <div className="grid gap-2">
                  <Label htmlFor="group-options">共用选项</Label>
                  <Input id="group-options" value={sharedOptions} onChange={(e) => setSharedOptions(e.target.value)} placeholder="True / False / Not Given" />
                </div>
              )}
              {params.prototype === 'fill' && (
                <div className="grid gap-2">
                  <Label htmlFor="group-bank">词库</Label>
                  <Input id="group-bank" value={wordBank} onChange={(e) => setWordBank(e.target.value)} placeholder="用 / 隔开" />
                </div>
              )}
              {hasLayout && (
                <div className="grid gap-2">
                  <Label htmlFor="group-layout">版式</Label>
                  <Textarea id="group-layout" rows={8} className="font-mono text-sm" value={layout} onChange={(e) => setLayout(e.target.value)} placeholder="空位写 [[1]]、[[2]]…" />
                </div>
              )}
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
