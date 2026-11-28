import React, { useEffect, useMemo, useState } from 'react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import { ChevronDown, FileImage, LayoutList, Loader2, Pencil, Plus, Sparkles } from 'lucide-react';
import {
  AlertDialog,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card } from '@/components/ui/card';
import { Label } from '@/components/ui/label';
import { Switch } from '@/components/ui/switch';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';
import { EmptyState } from '@/components/EmptyState/EmptyState';
import { InlineError } from '@/components/InlineError';
import { useToast } from '@/components/Toast/ToastContainer';
import { cn } from '@/lib/utils';
import { examService } from '@/services/examService';
import { passageService } from '@/services/passageService';
import { dropUnpairedBold } from '@/utils/markdownText';
import { formatExamDuration } from '@/utils/exam';
import { examItemNumbers, formatPoints, needsCheck, sectionNote } from '@/utils/examDisplay';
import { SKILL_LABEL, type ExamDetail, type ExamGroupDetail, type ExamItem, type ExamSectionDetail } from '@/types/exam';
import type { PassageSentence } from '@/types/passage';
import { ExamMarkdown } from '../exam-practice/ExamMarkdown';
import { AddQuestionSetDialog } from './AddQuestionSetDialog';
import { GroupEditDialog } from './GroupEditDialog';
import { ItemEditDialog } from './ItemEditDialog';
import { PaperGroupBlock } from './PaperGroupBlock';
import { RedoGroupDialog } from './RedoGroupDialog';
import { SectionEditDialog } from './SectionEditDialog';
import { SourceSheet } from './SourceSheet';
import type { MaterialTitles } from './useMaterialTitles';

export interface ExamPaperTabProps {
  exam: ExamDetail;
  titles: MaterialTitles;
  /** 有规划 / 出题 / 录入在跑（试卷会被改）：不能改、不能重做 */
  busy: boolean;
  /** 原卷页面：页码 → 图片地址（照原卷录入） */
  sourcePages: Map<number, string>;
  onChanged: (exam: ExamDetail) => void;
  /** 出 / 重出这几组（AI 出的卷） */
  onGenerate: (groupIds: number[]) => void;
  /** 重新录入这几组（照原卷录入的卷） */
  onRetranscribe: (groupIds: number[], note: string | null) => Promise<boolean>;
  /** 还没有结构时：按出卷方向规划 */
  onPlan: () => void;
}

/** 一篇文章的段落：按句子的「新段落」标记分段 */
function paragraphsOf(sentences: PassageSentence[]): string[] {
  const out: string[][] = [];
  for (const s of sentences) {
    if (out.length === 0 || s.paragraph) out.push([]);
    out[out.length - 1].push(s.en);
  }
  return out.map((p) => p.join(' '));
}

const SHOW_ANSWERS_KEY = 'pindu.examPaper.showAnswers';

/**
 * 「试卷」页签：按卷面显示整份试卷——部分标题与说明、文章、各组题（与考试页同样的排法），
 * 「显示答案」打开时标出正确答案与解析。照原卷录入的试卷在上面显示录入说明与待核对的题数，可以对照原卷。
 * 改题、改题组、重做、删除都在悬停出现的按钮与 ⋯ 里。
 */
export const ExamPaperTab: React.FC<ExamPaperTabProps> = ({ exam, titles, busy, sourcePages, onChanged, onGenerate, onRetranscribe, onPlan }) => {
  const toast = useToast();
  const transcribed = exam.origin === 'transcribed';
  const [showAnswers, setShowAnswers] = useState(() => {
    try {
      return localStorage.getItem(SHOW_ANSWERS_KEY) === '1';
    } catch {
      return false;
    }
  });
  const toggleAnswers = (v: boolean) => {
    setShowAnswers(v);
    try {
      localStorage.setItem(SHOW_ANSWERS_KEY, v ? '1' : '0');
    } catch {
      // 记不住只是下次打开要重新打开
    }
  };
  const [understandingOpen, setUnderstandingOpen] = useState(false);
  const [adding, setAdding] = useState(false);
  const [editingItem, setEditingItem] = useState<{ item: ExamItem; group: ExamGroupDetail; number: string } | null>(null);
  const [editingGroup, setEditingGroup] = useState<{ group: ExamGroupDetail; listening: boolean } | null>(null);
  const [redoing, setRedoing] = useState<ExamGroupDetail | null>(null);
  const [editingSection, setEditingSection] = useState<ExamSectionDetail | null>(null);
  const [sourcePage, setSourcePage] = useState<number | null>(null);
  const [deleting, setDeleting] = useState<ExamGroupDetail | null>(null);
  const [deleteBusy, setDeleteBusy] = useState(false);
  const [deleteError, setDeleteError] = useState<string | null>(null);

  const numbers = useMemo(() => examItemNumbers(exam.sections), [exam.sections]);
  const allItems = useMemo(() => exam.sections.flatMap((s) => s.groups.flatMap((g) => g.items)), [exam.sections]);
  const toCheck = allItems.filter(needsCheck).length;
  const aiAnswers = allItems.filter((it) => it.source.answerFrom === 'ai').length;

  // 题组用到的文章：按卷面显示原文
  const [passages, setPassages] = useState<Map<number, { title: string; paragraphs: string[] }>>(new Map());
  const passageIds = useMemo(
    () => [...new Set(exam.sections.flatMap((s) => s.groups.map((g) => (g.material.source === 'passage' ? g.material.passageId : null)).filter((id): id is number => id != null)))],
    [exam.sections]
  );
  useEffect(() => {
    const missing = passageIds.filter((id) => !passages.has(id));
    if (missing.length === 0) return;
    let alive = true;
    void Promise.all(missing.map((id) => passageService.getPassage(id))).then((results) => {
      if (!alive) return;
      setPassages((old) => {
        const next = new Map(old);
        results.forEach((r, i) => r.success && next.set(missing[i], { title: r.data.title, paragraphs: paragraphsOf(r.data.sentences) }));
        return next;
      });
    });
    return () => {
      alive = false;
    };
  }, [passageIds]);

  const confirmItem = async (item: ExamItem) => {
    const result = await examService.resolveItems([item.id]);
    if (!result.success) return toast.showError('无法确认', result.error);
    onChanged(result.data);
  };

  const removeGroup = async () => {
    if (!deleting?.id) return;
    setDeleteBusy(true);
    setDeleteError(null);
    const result = await examService.deleteGroup(deleting.id);
    setDeleteBusy(false);
    if (!result.success) {
      setDeleteError(result.error);
      return;
    }
    toast.showSuccess(`已删除「${deleting.typeName}」`);
    setDeleting(null);
    onChanged(result.data);
  };

  const notes = (exam.sourceNote ?? '').split('\n').map((l) => l.trim()).filter(Boolean);

  return (
    <div className="flex flex-col gap-4">
      {exam.understanding && (
        <Card className="gap-0 p-0">
          <button
            type="button"
            className="flex w-full items-center gap-2 px-5 py-3 text-left outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50"
            onClick={() => setUnderstandingOpen((o) => !o)}
            aria-expanded={understandingOpen}
          >
            <span className="text-sm font-semibold">对这场考试的理解</span>
            <ChevronDown className={cn('ml-auto size-4 text-muted-foreground transition-transform', understandingOpen && 'rotate-180')} />
          </button>
          {understandingOpen && (
            <div className="border-t px-5 py-4">
              <div className="markdown-body text-sm select-text">
                <ReactMarkdown remarkPlugins={[remarkGfm]}>{dropUnpairedBold(exam.understanding)}</ReactMarkdown>
              </div>
            </div>
          )}
        </Card>
      )}

      {transcribed && (notes.length > 0 || toCheck > 0 || aiAnswers > 0) && (
        <Card className="gap-2 px-5 py-4">
          <div className="text-sm font-semibold">录入说明</div>
          <ul className="flex list-disc flex-col gap-1 pl-5 text-sm text-muted-foreground select-text">
            {toCheck > 0 && <li className="text-warning">{toCheck} 道题待核对</li>}
            {aiAnswers > 0 && <li>{aiAnswers === allItems.length ? '原卷没有答案，答案由 AI 给出' : `${aiAnswers} 道题原卷没有答案，答案由 AI 给出`}</li>}
            {notes.map((n, i) => (
              <li key={i}>{n}</li>
            ))}
          </ul>
        </Card>
      )}

      {exam.sections.length > 0 && (
        <div className="flex min-h-8 items-center justify-end gap-3">
          <div className="flex items-center gap-2">
            <Switch id="exam-show-answers" checked={showAnswers} onCheckedChange={toggleAnswers} />
            <Label htmlFor="exam-show-answers" className="font-normal">
              显示答案
            </Label>
          </div>
          {transcribed && sourcePages.size > 0 && (
            <Button variant="outline" size="sm" onClick={() => setSourcePage(1)}>
              <FileImage />
              原卷
            </Button>
          )}
          {!transcribed && (
            <Button variant="outline" size="sm" onClick={() => setAdding(true)} disabled={busy}>
              <Plus />
              加入已有的题组
            </Button>
          )}
        </div>
      )}

      {exam.sections.length === 0 ? (
        transcribed ? (
          <EmptyState icon={<LayoutList />} title="还没有录入内容" />
        ) : (
          <EmptyState icon={<LayoutList />} title="还没有试卷内容">
            <div className="flex gap-2">
              <Button onClick={onPlan} disabled={busy}>
                <Sparkles />
                按出卷方向规划
              </Button>
              <Button variant="outline" onClick={() => setAdding(true)} disabled={busy}>
                <Plus />
                加入已有的题组
              </Button>
            </div>
          </EmptyState>
        )
      ) : (
        <Card className="gap-10 px-10 py-8">
          {exam.sections.map((section) => {
            const score = section.groups.reduce((sum, g) => sum + g.count * g.points, 0);
            const time = formatExamDuration(section.timeLimitSec);
            let shownPassage: number | null = null;
            return (
              <section key={section.id} className="group/section flex flex-col gap-6">
                <header className="flex flex-col gap-2 border-b pb-3">
                  <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
                    <h2 className="text-lg font-semibold">{section.title}</h2>
                    <Badge variant="outline" className="font-normal">
                      {SKILL_LABEL[section.skill]}
                    </Badge>
                    <span className="text-sm text-muted-foreground tabular-nums">{[`${formatPoints(score)} 分`, time ? `限时 ${time}` : ''].filter(Boolean).join(' · ')}</span>
                    <Tooltip>
                      <TooltipTrigger asChild>
                        <Button variant="ghost" size="icon-sm" className="ml-auto self-center opacity-0 group-hover/section:opacity-100 focus-visible:opacity-100" aria-label="编辑这一部分" onClick={() => setEditingSection(section)} disabled={busy}>
                          <Pencil />
                        </Button>
                      </TooltipTrigger>
                      <TooltipContent>编辑这一部分</TooltipContent>
                    </Tooltip>
                  </div>
                  {sectionNote(section) && <ExamMarkdown text={sectionNote(section)} className="text-sm" />}
                </header>
                {section.groups.map((group, i) => {
                  // 连着用同一篇文章的几组：文章只显示一次
                  const m = group.material;
                  const passageId = m.source === 'passage' ? m.passageId : null;
                  const passage = passageId != null && passageId !== shownPassage ? passages.get(passageId) : undefined;
                  if (passageId != null) shownPassage = passageId;
                  return (
                    <React.Fragment key={group.id ?? i}>
                      {passage && (
                        <article className="flex flex-col gap-2 rounded-lg bg-muted/40 px-5 py-4">
                          {(() => {
                            // 文章没有自己的标题（存的是部分标题）时不重复显示
                            const own = passage.title.trim() !== '' && !section.title.trim().startsWith(passage.title.trim());
                            const label = section.skill === 'listening' ? (own ? `听力原文 · ${passage.title}` : '听力原文') : own ? passage.title : '';
                            return label ? <div className="text-sm font-medium text-muted-foreground select-none">{label}</div> : null;
                          })()}
                          {passage.paragraphs.map((p, k) => (
                            <p key={k} className="leading-relaxed select-text">
                              {p}
                            </p>
                          ))}
                        </article>
                      )}
                      {m.source === 'word_book' && <p className="text-sm text-muted-foreground">词汇本：{titles.books[m.bookId] ?? '…'}</p>}
                      <PaperGroupBlock
                        group={group}
                        numbers={numbers}
                        showAnswers={showAnswers}
                        transcribed={transcribed}
                        busy={busy}
                        onEditItem={(item) => setEditingItem({ item, group, number: numbers.get(item.id) ?? '' })}
                        onConfirmItem={(item) => void confirmItem(item)}
                        onEditGroup={() => setEditingGroup({ group, listening: section.skill === 'listening' })}
                        onRedo={() => (transcribed ? setRedoing(group) : group.id && onGenerate([group.id]))}
                        onDelete={() => {
                          setDeleteError(null);
                          setDeleting(group);
                        }}
                        onShowSource={transcribed && sourcePages.size > 0 ? setSourcePage : undefined}
                      />
                    </React.Fragment>
                  );
                })}
              </section>
            );
          })}
        </Card>
      )}

      <AddQuestionSetDialog
        exam={exam}
        open={adding}
        onOpenChange={setAdding}
        onAdded={(next, name) => {
          toast.showSuccess(`已加入「${name}」`);
          onChanged(next);
        }}
      />
      <ItemEditDialog
        target={editingItem}
        transcribed={transcribed}
        sourcePages={sourcePages}
        onClose={() => setEditingItem(null)}
        onSaved={(next) => {
          setEditingItem(null);
          toast.showSuccess('已保存');
          onChanged(next);
        }}
      />
      <GroupEditDialog
        target={editingGroup}
        transcribed={transcribed}
        sourcePages={sourcePages}
        onClose={() => setEditingGroup(null)}
        onSaved={(next) => {
          setEditingGroup(null);
          toast.showSuccess('已保存');
          onChanged(next);
        }}
      />
      <SectionEditDialog
        section={editingSection}
        onClose={() => setEditingSection(null)}
        onSaved={(next) => {
          setEditingSection(null);
          toast.showSuccess('已保存');
          onChanged(next);
        }}
      />
      <RedoGroupDialog
        group={redoing}
        onClose={() => setRedoing(null)}
        onSubmit={async (note) => {
          if (!redoing?.id) return false;
          const ok = await onRetranscribe([redoing.id], note);
          if (ok) setRedoing(null);
          return ok;
        }}
      />
      <SourceSheet pages={sourcePages} page={sourcePage} onClose={() => setSourcePage(null)} />

      <AlertDialog open={deleting !== null} onOpenChange={(o) => !o && !deleteBusy && setDeleting(null)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>删除「{deleting?.typeName}」这一组？</AlertDialogTitle>
            <AlertDialogDescription>这一组的 {deleting?.items.length ?? 0} 道题会从试卷里删掉；部分里没有题了会连同部分一起删掉。用到的短文不受影响。</AlertDialogDescription>
          </AlertDialogHeader>
          {deleteError && <InlineError title="无法删除这一组">{deleteError}</InlineError>}
          <AlertDialogFooter>
            <AlertDialogCancel disabled={deleteBusy}>取消</AlertDialogCancel>
            <Button variant="destructive" onClick={() => void removeGroup()} disabled={deleteBusy}>
              {deleteBusy && <Loader2 className="animate-spin" />}
              删除这一组
            </Button>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
};
