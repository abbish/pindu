import React, { useEffect, useState } from 'react';
import { Loader2, Plus, X } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { Textarea } from '@/components/ui/textarea';
import { InlineError } from '@/components/InlineError';
import { examService } from '@/services/examService';
import type { ExamDetail, ExamGroupDetail, ExamItem, Figure, ItemAnswer, ItemContent } from '@/types/exam';
import { ExamFigure } from '../exam-practice/ExamFigure';
import { FigurePicker } from './FigurePicker';

export interface ItemEditDialogProps {
  /** number：卷面上显示的题号 */
  target: { item: ExamItem; group: ExamGroupDetail; number: string } | null;
  /** 照原卷录入：可以改原题号、框插图；保存即算核对过 */
  transcribed: boolean;
  sourcePages: Map<number, string>;
  onClose: () => void;
  onSaved: (exam: ExamDetail) => void;
}

const letter = (i: number) => String.fromCharCode(65 + i);

/** 「B A C」「2 1 3」→ 下标；写得不对返回 null */
export function parseOrder(text: string, count: number): number[] | null {
  const tokens = text.trim().toUpperCase().split(/[\s,，、→>-]+/).filter(Boolean);
  const order = tokens.map((t) => (/^\d+$/.test(t) ? Number(t) - 1 : t.length === 1 ? t.charCodeAt(0) - 65 : -1));
  const sorted = [...order].sort((a, b) => a - b);
  return order.length === count && sorted.every((v, i) => v === i) ? order : null;
}

/**
 * 修改一道题（按作答原型的表单）：题干 / 选项 / 正确答案 / 可接受的写法 / 片段与顺序 / 题目与范文、解析；
 * 照原卷录入的题还能改原题号、框选插图，保存后算核对过。框插图在同一个弹窗里切换成框选视图
 */
export const ItemEditDialog: React.FC<ItemEditDialogProps> = ({ target, transcribed, sourcePages, onClose, onSaved }) => {
  const [content, setContent] = useState<ItemContent | null>(null);
  const [answer, setAnswer] = useState<ItemAnswer | null>(null);
  const [explanation, setExplanation] = useState('');
  const [label, setLabel] = useState('');
  const [accepted, setAccepted] = useState('');
  const [orderText, setOrderText] = useState('');
  const [segmentsText, setSegmentsText] = useState('');
  const [figure, setFigure] = useState<Figure | null>(null);
  const [picking, setPicking] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!target) return;
    const { item } = target;
    setContent(item.content);
    setAnswer(item.answer);
    setExplanation(item.explanation ?? '');
    setLabel(item.source.label ?? '');
    setAccepted(item.answer.prototype === 'fill' ? item.answer.accepted.join(' / ') : '');
    setSegmentsText(item.content.prototype === 'order' ? item.content.segments.join('\n') : '');
    setOrderText(item.answer.prototype === 'order' ? item.answer.order.map(letter).join(' ') : '');
    setFigure(item.source.figure);
    setPicking(false);
    setError(null);
  }, [target]);

  if (!target || !content || !answer) return null;
  const params = target.group.params;
  const sharedOptions = params.prototype === 'select' ? params.options : [];
  const options = sharedOptions.length > 0 ? sharedOptions : content.prototype === 'select' ? content.options : [];
  const multi = params.prototype === 'select' && params.multi;

  const save = async () => {
    let c = content;
    let a = answer;
    if (c.prototype === 'fill' && a.prototype === 'fill') {
      a = { prototype: 'fill', accepted: accepted.split('/').map((s) => s.trim()).filter(Boolean) };
    }
    if (c.prototype === 'order') {
      const segments = segmentsText.split('\n').map((s) => s.trim()).filter(Boolean);
      const order = parseOrder(orderText, segments.length);
      if (!order) return setError(`正确顺序要把 ${segments.map((_, i) => letter(i)).join('、')} 各写一次`);
      c = { prototype: 'order', segments };
      a = { prototype: 'order', order };
    }
    setSaving(true);
    setError(null);
    const result = await examService.updateItem({
      itemId: target.item.id,
      item: { content: c, answer: a, explanation: explanation.trim() || null, source: { label: label.trim() || null, figure, answerFrom: null, doubt: null } },
      resolved: transcribed,
      clearFigure: transcribed && figure == null && target.item.source.figure != null,
    });
    setSaving(false);
    if (!result.success) return setError(result.error);
    onSaved(result.data);
  };

  const fields = (() => {
    switch (content.prototype) {
      case 'select':
        return (
          <>
            <div className="grid gap-2">
              <Label htmlFor="item-stem">题干</Label>
              <Textarea id="item-stem" rows={2} value={content.stem} onChange={(e) => setContent({ ...content, stem: e.target.value })} />
            </div>
            <div className="grid gap-2">
              <Label>{sharedOptions.length > 0 ? '正确答案' : '选项与正确答案'}</Label>
              {multi ? (
                <div className="flex flex-col gap-1.5">
                  {options.map((o, i) => {
                    const correct = answer.prototype === 'select' ? answer.correct : [];
                    return (
                      <div key={i} className="flex items-center gap-2">
                        <Checkbox
                          checked={correct.includes(i)}
                          aria-label={`${letter(i)} 是正确答案`}
                          onCheckedChange={(v) => setAnswer({ prototype: 'select', correct: v ? [...correct, i].sort() : correct.filter((x) => x !== i) })}
                        />
                        <OptionField index={i} value={o} shared={sharedOptions.length > 0} onChange={(text) => content.prototype === 'select' && setContent({ ...content, options: content.options.map((x, k) => (k === i ? text : x)) })} onRemove={() => content.prototype === 'select' && setContent({ ...content, options: content.options.filter((_, k) => k !== i) })} />
                      </div>
                    );
                  })}
                </div>
              ) : (
                <RadioGroup value={answer.prototype === 'select' ? String(answer.correct[0] ?? '') : ''} onValueChange={(v) => setAnswer({ prototype: 'select', correct: [Number(v)] })} className="gap-1.5">
                  {options.map((o, i) => (
                    <div key={i} className="flex items-center gap-2">
                      <RadioGroupItem value={String(i)} aria-label={`${letter(i)} 是正确答案`} />
                      <OptionField index={i} value={o} shared={sharedOptions.length > 0} onChange={(text) => content.prototype === 'select' && setContent({ ...content, options: content.options.map((x, k) => (k === i ? text : x)) })} onRemove={() => content.prototype === 'select' && setContent({ ...content, options: content.options.filter((_, k) => k !== i) })} />
                    </div>
                  ))}
                </RadioGroup>
              )}
              {sharedOptions.length === 0 && (
                <Button type="button" variant="ghost" size="sm" className="self-start" onClick={() => setContent({ ...content, options: [...content.options, ''] })}>
                  <Plus />
                  添加选项
                </Button>
              )}
            </div>
          </>
        );
      case 'match':
        return (
          <>
            <div className="grid gap-2">
              <Label htmlFor="item-prompt">条目</Label>
              <Input id="item-prompt" value={content.prompt} onChange={(e) => setContent({ ...content, prompt: e.target.value })} />
            </div>
            <div className="grid gap-2">
              <Label>正确答案</Label>
              <Select value={answer.prototype === 'match' ? answer.key : undefined} onValueChange={(key) => setAnswer({ prototype: 'match', key })}>
                <SelectTrigger className="w-full" aria-label="正确答案">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {(params.prototype === 'match' ? params.bank : []).map((b) => (
                    <SelectItem key={b.key} value={b.key}>
                      <span className="font-medium">{b.key}</span>
                      <span className="truncate">{b.text}</span>
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>
          </>
        );
      case 'fill':
        return (
          <>
            {content.text != null && (
              <div className="grid gap-2">
                <Label htmlFor="item-text">句子</Label>
                <Textarea id="item-text" rows={2} value={content.text} onChange={(e) => setContent({ ...content, text: e.target.value })} />
              </div>
            )}
            <div className="grid gap-2">
              <Label htmlFor="item-accepted">答案</Label>
              <Input id="item-accepted" value={accepted} onChange={(e) => setAccepted(e.target.value)} placeholder="几种写法都算对时用 / 分开" />
            </div>
          </>
        );
      case 'order':
        return (
          <>
            <div className="grid gap-2">
              <Label htmlFor="item-segments">片段（每行一个，按卷面上的顺序）</Label>
              <Textarea id="item-segments" rows={4} value={segmentsText} onChange={(e) => setSegmentsText(e.target.value)} />
            </div>
            <div className="grid gap-2">
              <Label htmlFor="item-order">正确顺序</Label>
              <Input id="item-order" value={orderText} onChange={(e) => setOrderText(e.target.value)} placeholder="例如：B A C" />
            </div>
          </>
        );
      case 'write':
        return (
          <>
            <div className="grid gap-2">
              <Label htmlFor="item-prompt">题目</Label>
              <Textarea id="item-prompt" rows={4} value={content.prompt} onChange={(e) => setContent({ ...content, prompt: e.target.value })} />
            </div>
            <div className="grid gap-2">
              <Label htmlFor="item-reference">参考范文</Label>
              <Textarea id="item-reference" rows={4} value={content.reference ?? ''} onChange={(e) => setContent({ ...content, reference: e.target.value || null })} />
            </div>
          </>
        );
      case 'speak':
        return (
          <>
            <div className="grid gap-2">
              <Label htmlFor="item-prompt">题目</Label>
              <Textarea id="item-prompt" rows={3} value={content.prompt} onChange={(e) => setContent({ ...content, prompt: e.target.value })} />
            </div>
            {params.prototype === 'speak' && params.mode === 'read_aloud' && (
              <div className="grid gap-2">
                <Label htmlFor="item-read">朗读的文字</Label>
                <Textarea id="item-read" rows={3} value={content.text ?? ''} onChange={(e) => setContent({ ...content, text: e.target.value || null })} />
              </div>
            )}
          </>
        );
    }
  })();

  return (
    <Dialog open onOpenChange={(o) => !o && !saving && onClose()}>
      <DialogContent className={picking ? 'flex h-[85vh] flex-col sm:max-w-4xl' : 'flex max-h-[85vh] flex-col sm:max-w-2xl'}>
        <DialogHeader>
          <DialogTitle>{picking ? '框选插图' : `修改第 ${target.number} 题`}</DialogTitle>
        </DialogHeader>
        {picking ? (
          <FigurePicker
            pages={sourcePages}
            initial={figure}
            onCancel={() => setPicking(false)}
            onPick={(f) => {
              setFigure(f);
              setPicking(false);
            }}
          />
        ) : (
          <>
            <div className="-mx-6 flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto px-6">
              {transcribed && (
                <div className="grid gap-2">
                  <Label htmlFor="item-label">原题号</Label>
                  <Input id="item-label" className="w-32" value={label} onChange={(e) => setLabel(e.target.value)} />
                </div>
              )}
              {fields}
              <div className="grid gap-2">
                <Label htmlFor="item-explanation">解析</Label>
                <Textarea id="item-explanation" rows={2} value={explanation} onChange={(e) => setExplanation(e.target.value)} />
              </div>
              {transcribed && sourcePages.size > 0 && (
                <div className="grid gap-2">
                  <Label>插图</Label>
                  {figure && <ExamFigure figure={figure} />}
                  <div className="flex gap-2">
                    <Button type="button" variant="outline" size="sm" onClick={() => setPicking(true)}>
                      {figure ? '重新框选…' : '框选插图…'}
                    </Button>
                    {figure && (
                      <Button type="button" variant="ghost" size="sm" onClick={() => setFigure(null)}>
                        去掉插图
                      </Button>
                    )}
                  </div>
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

/** 一个选项：字母 + 文字（共用选项只显示，不在这里改） */
const OptionField: React.FC<{ index: number; value: string; shared: boolean; onChange: (text: string) => void; onRemove: () => void }> = ({ index, value, shared, onChange, onRemove }) => (
  <>
    <span className="w-5 shrink-0 text-sm text-muted-foreground tabular-nums">{letter(index)}.</span>
    {shared ? (
      <span className="min-w-0 flex-1 text-sm">{value}</span>
    ) : (
      <>
        <Input className="h-8 min-w-0 flex-1" value={value} onChange={(e) => onChange(e.target.value)} aria-label={`选项 ${letter(index)}`} />
        <Button type="button" variant="ghost" size="icon-sm" aria-label={`删除选项 ${letter(index)}`} onClick={onRemove}>
          <X />
        </Button>
      </>
    )}
  </>
);
