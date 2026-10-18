import React, { useEffect, useState } from 'react';
import { Loader2, Sparkles } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { InlineError } from '@/components/InlineError';
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import { useMaterialSettings } from '@/hooks/useMaterialSettings';
import { passageService } from '@/services/passageService';
import { DIFFICULTY_LABEL, MODE_TAB_TITLE } from '@/utils/passage';
import type { PassageMode, QuestionDifficulty, QuestionSetSpec } from '@/types/passage';

export interface QuestionSetDialogProps {
  isOpen: boolean;
  onClose: () => void;
  passageId: number;
  /** 短文的英语水平（决定默认题量与难度） */
  level: string;
  /** 打开时选中的方式（阅读理解 / 听力练习），可在弹窗里改 */
  mode: PassageMode;
  /** 各方式已有的题组数（默认名称“第 N 套”） */
  existingSets: Record<PassageMode, number>;
  /** 有词汇可练（没有词汇时不能出词汇理解题） */
  vocabReady?: boolean;
  /** 开始生成（关闭弹窗后仍在生成，完成时页面刷新） */
  onStarted: (jobId: string, mode: PassageMode) => void;
  /** 只能出这一种（词汇本只有词汇理解，D69）：不显示方式切换，标题写明 */
  lockMode?: boolean;
}

type CountKey = 'cloze' | 'choice' | 'trueFalse' | 'open' | 'wordMeaning' | 'wordContext' | 'wordSynonym' | 'wordFill' | 'wordMatch';

const TYPES: { key: CountKey; label: string; hint?: string; max: number }[] = [
  { key: 'cloze', label: '选词填空', max: 8 },
  { key: 'choice', label: '选择题', max: 6 },
  { key: 'trueFalse', label: '判断题', max: 5 },
  { key: 'open', label: '开放题', max: 2 },
];
/** 词汇理解的题型：全英文，交卷后再看中文 */
const VOCAB_TYPES: { key: CountKey; label: string; hint: string; max: number; unit?: string }[] = [
  { key: 'wordMatch', label: '词义配对', hint: '一组 4–8 个词和打乱的英文定义一一配对', max: 3, unit: '组' },
  { key: 'wordMeaning', label: '看词选释义', hint: '从 4 条英文释义里选出它的意思', max: 10 },
  { key: 'wordContext', label: '语境义', hint: '这句话里它是什么意思，优先用原文的句子', max: 10 },
  { key: 'wordSynonym', label: '近义替换', hint: '哪个词放进句子意思不变', max: 10 },
  { key: 'wordFill', label: '选词完成句子', hint: '看句子的意思，选出空里该填的词', max: 10 },
];
/** 词汇理解的默认题量 */
const VOCAB_DEFAULT = { wordMatch: 1, wordMeaning: 3, wordContext: 3, wordSynonym: 2, wordFill: 2 };
const DIFFICULTIES: QuestionDifficulty[] = ['basic', 'standard', 'advanced'];

/** 默认题量与难度：按短文的英语水平 */
export function defaultSpec(level: string): QuestionSetSpec {
  if (level === 'a1') return { cloze: 4, choice: 2, trueFalse: 3, open: 1, difficulty: 'basic' };
  if (level === 'a2') return { cloze: 5, choice: 3, trueFalse: 2, open: 1, difficulty: 'standard' };
  return { cloze: 6, choice: 4, trueFalse: 2, open: 1, difficulty: 'standard' };
}

/**
 * 生成题组（Dialog 表单）：用于阅读理解 / 听力练习 / 词汇理解，每种题型的数量、难度、题组名称 → AI 出一套题。
 * 词汇理解是全英文的词义理解题（看词选释义、语境义、近义替换），练这一篇的词汇。
 * 生成中可以关闭弹窗，完成后题组出现在对应的页签。
 */
export const QuestionSetDialog: React.FC<QuestionSetDialogProps> = ({ isOpen, onClose, passageId, level, mode: initialMode, existingSets, vocabReady = true, onStarted, lockMode = false }) => {
  const [mode, setMode] = useState<PassageMode>(initialMode);
  const [spec, setSpec] = useState<QuestionSetSpec>(() => ({ ...defaultSpec(level), ...VOCAB_DEFAULT }));
  const [name, setName] = useState('');
  const [starting, setStarting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const materialSettings = useMaterialSettings();
  useEffect(() => {
    if (!isOpen) return;
    // 题量按短文水平；难度可在「设置 → 素材与计划」固定
    const spec = { ...defaultSpec(level), ...VOCAB_DEFAULT };
    const difficulty = materialSettings?.questionDifficulty;
    setSpec(difficulty && difficulty !== 'auto' ? { ...spec, difficulty } : spec);
    setName('');
    setError(null);
    setMode(initialMode);
  }, [isOpen, level, materialSettings, initialMode]);

  const vocab = mode === 'vocab';
  const types = vocab ? VOCAB_TYPES : TYPES;
  const count = (k: CountKey) => spec[k] ?? 0;
  const total = types.reduce((n, t) => n + count(t.key), 0);
  /** 底部的题量：配对按组算 */
  const totalLabel = vocab
    ? [count('wordMatch') > 0 && `配对 ${count('wordMatch')} 组`, total - count('wordMatch') > 0 && `${total - count('wordMatch')} 道题`].filter(Boolean).join(' + ')
    : `共 ${total} 题`;
  /** 只交这个方式用的题型：其他题型都是 0 */
  const requestSpec = (): QuestionSetSpec =>
    vocab
      ? { cloze: 0, choice: 0, trueFalse: 0, open: 0, wordMeaning: count('wordMeaning'), wordContext: count('wordContext'), wordSynonym: count('wordSynonym'), wordFill: count('wordFill'), wordMatch: count('wordMatch'), difficulty: spec.difficulty }
      : { cloze: spec.cloze, choice: spec.choice, trueFalse: spec.trueFalse, open: spec.open, difficulty: spec.difficulty };

  /** 出题是后台任务：提交后关闭弹窗，进度在页面和顶栏任务按钮里 */
  const generate = async () => {
    setStarting(true);
    setError(null);
    const result = await passageService.startQuestionSetGeneration({ passageId, mode, name: name.trim() || null, spec: requestSpec() });
    setStarting(false);
    if (result.success) {
      onStarted(result.data, mode);
      onClose();
    } else {
      setError(result.error);
    }
  };

  return (
    <Dialog open={isOpen} onOpenChange={(open) => !open && !starting && onClose()}>
      <DialogContent className="sm:max-w-lg" aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>{lockMode ? `生成${MODE_TAB_TITLE[mode]}题组` : '生成题组'}</DialogTitle>
        </DialogHeader>

        <div className="flex flex-col gap-4">
          {!lockMode && (
          <ToggleGroup
            type="single"
            value={mode}
            onValueChange={(v) => v && setMode(v as PassageMode)}
            className="self-start rounded-lg bg-muted p-0.5"
            aria-label="用于"
            disabled={starting}
          >
            {(
              [
                ['reading', '阅读理解'],
                ['listening', '听力练习'],
                ['vocab', '词汇理解'],
              ] as const
            ).map(([value, label]) => (
              <ToggleGroupItem key={value} value={value} className="h-7 rounded-md px-3 text-sm data-[state=on]:bg-background data-[state=on]:shadow-sm">
                {label}
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
          )}
          <div className="flex flex-col divide-y rounded-lg border">
            {types.map((t) => (
              <div key={t.key} className="flex items-center gap-4 px-3 py-2.5">
                <div className="min-w-0 flex-1">
                  <div className="text-sm font-medium">{t.label}</div>
                  {t.hint && <div className="text-xs text-muted-foreground">{t.hint}</div>}
                </div>
                <Select value={String(count(t.key))} onValueChange={(v) => setSpec((s) => ({ ...s, [t.key]: Number(v) }))} disabled={starting}>
                  <SelectTrigger className="w-24" aria-label={`${t.label}数量`}>
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {Array.from({ length: t.max + 1 }, (_, n) => (
                      <SelectItem key={n} value={String(n)}>
                        {n === 0 ? '0' : `${n} ${t.key === 'cloze' ? '空' : ('unit' in t && t.unit) || '道'}`}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </div>
            ))}
          </div>

          <div className="flex items-center justify-between gap-4">
            <Label>难度</Label>
            <ToggleGroup
              type="single"
              value={spec.difficulty}
              onValueChange={(v) => v && setSpec((s) => ({ ...s, difficulty: v as QuestionDifficulty }))}
              className="rounded-lg bg-muted p-0.5"
              aria-label="难度"
              disabled={starting}
            >
              {DIFFICULTIES.map((d) => (
                <ToggleGroupItem key={d} value={d} className="h-7 rounded-md px-3 text-sm data-[state=on]:bg-background data-[state=on]:shadow-sm">
                  {DIFFICULTY_LABEL[d]}
                </ToggleGroupItem>
              ))}
            </ToggleGroup>
          </div>

          <div className="space-y-2">
            <Label htmlFor="qs-name">题组名称</Label>
            <Input id="qs-name" value={name} maxLength={30} disabled={starting} onChange={(e) => setName(e.target.value)} placeholder={`第 ${existingSets[mode] + 1} 套`} />
          </div>

          {vocab && !vocabReady && <InlineError title="还不能出词汇理解题">这一篇还没有词汇，先在「词汇」里加上要练的词</InlineError>}
          {error && <InlineError title="无法生成题组">{error}</InlineError>}
        </div>

        <DialogFooter className="items-center">
          <span className="mr-auto text-xs text-muted-foreground">{total === 0 ? '请至少选择一种题型' : totalLabel}</span>
          <Button variant="outline" onClick={onClose}>
            取消
          </Button>
          <Button onClick={generate} disabled={starting || total === 0 || (vocab && !vocabReady)}>
            {starting ? <Loader2 className="animate-spin" /> : <Sparkles />}
            生成题组
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
};
