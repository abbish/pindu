import React, { useEffect, useMemo, useState } from 'react';
import { BookA, FileText, Film, Loader2, Search } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { Skeleton } from '@/components/ui/skeleton';
import { InlineError } from '@/components/InlineError';
import { ModeIcon } from '@/components/QuestionSets';
import { cn } from '@/lib/utils';
import { examService } from '@/services/examService';
import { passageService } from '@/services/passageService';
import { formatRelative } from '@/utils/datetime';
import { MODE_LABEL, specSummary } from '@/utils/passage';
import { SKILL_LABEL, type ExamDetail } from '@/types/exam';
import type { QuestionSetSummary } from '@/types/passage';

export interface AddQuestionSetDialogProps {
  exam: ExamDetail;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** 加好之后的试卷 */
  onAdded: (exam: ExamDetail, setName: string) => void;
}

/** 可选的一份素材：短文 / 场景片段 / 词汇本，带它的题组 */
interface MaterialOption {
  key: string;
  kind: 'passage' | 'clip' | 'word_book';
  title: string;
  sets: QuestionSetSummary[];
}

const KIND_ICON = { passage: FileText, clip: Film, word_book: BookA } as const;
const KIND_LABEL = { passage: '短文', clip: '场景片段', word_book: '词汇本' } as const;
/** 「放进哪个部分」：按题组的练习方式新建一个部分 */
const NEW_SECTION = 'new';

/**
 * 「加入已有的题组」（大弹窗）：左边选一份有题组的素材（短文、场景片段、词汇本），右边选它的一套题组，
 * 可选放进哪个部分；复制进试卷，原题组不受影响。
 */
export const AddQuestionSetDialog: React.FC<AddQuestionSetDialogProps> = ({ exam, open, onOpenChange, onAdded }) => {
  const [materials, setMaterials] = useState<MaterialOption[] | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [query, setQuery] = useState('');
  const [materialKey, setMaterialKey] = useState<string | null>(null);
  const [setId, setSetId] = useState<number | null>(null);
  const [sectionId, setSectionId] = useState<string>(NEW_SECTION);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = async () => {
    setMaterials(null);
    setLoadError(null);
    const result = await passageService.getPlanMaterialCandidates({});
    if (!result.success) {
      setLoadError(result.error);
      return;
    }
    const list: MaterialOption[] = [
      ...result.data.passages
        .filter((p) => p.sets.length > 0)
        .map((p) => ({ key: `p${p.passage.id}`, kind: p.passage.origin === 'video' ? ('clip' as const) : ('passage' as const), title: p.passage.title, sets: p.sets })),
      ...result.data.wordBooks.filter((b) => b.sets.length > 0).map((b) => ({ key: `b${b.id}`, kind: 'word_book' as const, title: b.title, sets: b.sets })),
    ];
    setMaterials(list);
  };

  useEffect(() => {
    if (!open) return;
    setQuery('');
    setMaterialKey(null);
    setSetId(null);
    setSectionId(NEW_SECTION);
    setError(null);
    void load();
  }, [open]);

  const shown = useMemo(() => {
    const q = query.trim().toLowerCase();
    return (materials ?? []).filter((m) => !q || m.title.toLowerCase().includes(q));
  }, [materials, query]);
  const material = materials?.find((m) => m.key === materialKey) ?? null;
  const chosenSet = material?.sets.find((s) => s.id === setId) ?? null;

  const submit = async () => {
    if (!chosenSet) {
      setError('先选一套题组');
      return;
    }
    setSaving(true);
    setError(null);
    const result = await examService.addQuestionSet({ examId: exam.id, setId: chosenSet.id, sectionId: sectionId === NEW_SECTION ? null : Number(sectionId) });
    setSaving(false);
    if (!result.success) {
      setError(result.error);
      return;
    }
    onAdded(result.data, chosenSet.name);
    onOpenChange(false);
  };

  return (
    <Dialog open={open} onOpenChange={(o) => !saving && onOpenChange(o)}>
      <DialogContent className="flex h-[85vh] flex-col gap-4 sm:max-w-4xl">
        <DialogHeader>
          <DialogTitle>加入已有的题组</DialogTitle>
        </DialogHeader>

        {loadError ? (
          <InlineError
            title="无法加载素材"
            actions={
              <Button size="sm" variant="outline" onClick={() => void load()}>
                重试
              </Button>
            }
          >
            {loadError}
          </InlineError>
        ) : (
          <div className="grid min-h-0 flex-1 grid-cols-[minmax(0,1fr)_minmax(0,1.2fr)] gap-4">
            {/* 素材 */}
            <div className="flex min-h-0 flex-col gap-2">
              <div className="relative">
                <Search className="absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground" />
                <Input value={query} onChange={(e) => setQuery(e.target.value)} placeholder="搜索素材" className="pl-8" aria-label="搜索素材" />
              </div>
              <div className="min-h-0 flex-1 overflow-y-auto rounded-lg border">
                {materials === null ? (
                  <div className="space-y-2 p-2">
                    {[0, 1, 2, 3].map((i) => (
                      <Skeleton key={i} className="h-10 w-full" />
                    ))}
                  </div>
                ) : shown.length === 0 ? (
                  <p className="p-4 text-sm text-muted-foreground">{materials.length === 0 ? '还没有出过题组的素材' : '没有找到这样的素材'}</p>
                ) : (
                  <ul className="p-1">
                    {shown.map((m) => {
                      const Icon = KIND_ICON[m.kind];
                      return (
                        <li key={m.key}>
                          <button
                            type="button"
                            onClick={() => {
                              setMaterialKey(m.key);
                              setSetId(m.sets.length === 1 ? m.sets[0].id : null);
                            }}
                            className={cn(
                              'flex w-full items-center gap-2 rounded-md px-2.5 py-2 text-left text-sm outline-none hover:bg-accent/60 focus-visible:ring-[3px] focus-visible:ring-ring/50',
                              materialKey === m.key && 'bg-accent text-accent-foreground'
                            )}
                          >
                            <Icon className="size-4 shrink-0 text-muted-foreground" />
                            <span className="min-w-0 flex-1 truncate">{m.title}</span>
                            <span className="shrink-0 text-xs text-muted-foreground">
                              {KIND_LABEL[m.kind]} · {m.sets.length} 套
                            </span>
                          </button>
                        </li>
                      );
                    })}
                  </ul>
                )}
              </div>
            </div>

            {/* 题组 */}
            <div className="flex min-h-0 flex-col gap-2">
              <div className="flex h-9 items-center text-sm font-medium">{material ? material.title : '题组'}</div>
              <div className="min-h-0 flex-1 overflow-y-auto rounded-lg border">
                {!material ? (
                  <p className="p-4 text-sm text-muted-foreground">先在左边选一份素材</p>
                ) : (
                  <ul className="space-y-1 p-1" role="radiogroup" aria-label="题组">
                    {material.sets.map((s) => (
                      <li key={s.id}>
                        <button
                          type="button"
                          role="radio"
                          aria-checked={setId === s.id}
                          onClick={() => setSetId(s.id)}
                          className={cn(
                            'flex w-full items-center gap-3 rounded-md border border-transparent px-3 py-2.5 text-left outline-none hover:bg-accent/60 focus-visible:ring-[3px] focus-visible:ring-ring/50',
                            setId === s.id && 'border-primary bg-accent/40'
                          )}
                        >
                          <ModeIcon mode={s.mode} className="size-4 shrink-0 text-muted-foreground" />
                          <div className="min-w-0 flex-1">
                            <div className="flex items-center gap-2 text-sm">
                              <span className="truncate font-medium">{s.name}</span>
                              <span className="shrink-0 text-xs text-muted-foreground">
                                {MODE_LABEL[s.mode]} · {formatRelative(s.createdAt)}
                              </span>
                            </div>
                            <div className="truncate text-xs text-muted-foreground">{specSummary(s.spec)}</div>
                          </div>
                        </button>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
              {exam.sections.length > 0 && (
                <div className="flex items-center gap-3">
                  <Label htmlFor="add-set-section" className="shrink-0">
                    放进
                  </Label>
                  <Select value={sectionId} onValueChange={setSectionId}>
                    <SelectTrigger id="add-set-section" className="w-full">
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectItem value={NEW_SECTION}>新的部分</SelectItem>
                      {exam.sections.map((s) => (
                        <SelectItem key={s.id} value={String(s.id)}>
                          {SKILL_LABEL[s.skill]} · {s.title}
                        </SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                </div>
              )}
            </div>
          </div>
        )}

        {error && <InlineError title="无法加入题组">{error}</InlineError>}
        <DialogFooter>
          <Button variant="outline" onClick={() => onOpenChange(false)} disabled={saving}>
            取消
          </Button>
          <Button onClick={() => void submit()} disabled={saving}>
            {saving && <Loader2 className="animate-spin" />}
            加入试卷
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
};
