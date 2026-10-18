import React, { useCallback, useEffect, useMemo, useState } from 'react';
import { InlineError } from '@/components/InlineError';
import { Loader2 } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Skeleton } from '@/components/ui/skeleton';
import { SettingsRow, SettingsSection } from '@/components/SettingsLayout/SettingsLayout';
import { useToast } from '@/components/Toast/ToastContainer';
import { useOnJobFinished } from '@/hooks/useJobs';
import { MaterialList, PracticeCards } from '@/components/PlanMaterials';
import { PlanPassagePicker, draftKey, toPassageInputs, type PlanPassageDraft } from '@/components/PlanPassagePicker';
import { studyService } from '@/services/studyService';
import { passageService } from '@/services/passageService';
import { formatDate } from '@/utils/datetime';
import { adjustDraft, draftOf, materialsFrom, practicesOfPlan, wordSourcesOf, type Material, type Practice } from '../create-plan/materials';
import type { StudyPlanWithProgress } from '@/types';
import type { PlanMaterialCandidates, PlanPassage } from '@/types/passage';

export interface PlanMaterialsEditorProps {
  plan: StudyPlanWithProgress;
  editable: boolean;
  onChanged: () => Promise<void> | void;
}

/** 计划里的练习 → 编辑态：同一个素材的几项合成一行（题组从候选里取，做过的锁定）；词汇本按词汇本合成一行 */
const toDrafts = (items: PlanPassage[], byKey: Map<string, Material>): PlanPassageDraft[] => {
  const drafts = new Map<string, PlanPassageDraft>();
  for (const p of items) {
    const key = p.wordBookId ? `b${p.wordBookId}` : `p${p.passageId}`;
    const m = byKey.get(key);
    const d = drafts.get(key) ?? {
      passageId: p.passageId,
      title: p.title,
      level: p.level,
      wordCount: m ? (m.kind === 'book' ? m.wordCount : m.textWords) : p.wordCount,
      sets: m?.sets ?? [],
      setIds: [],
      doneSetIds: [],
      isVideo: p.isVideo,
      ...(p.wordBookId ? { wordBookId: p.wordBookId } : {}),
    };
    if (p.awaitingSet) {
      d.pendingModes = [...(d.pendingModes ?? []), p.mode];
      d.generatable = [...(d.generatable ?? []), p.mode];
    } else if (p.setId !== null) d.setIds.push(p.setId);
    if (p.status === 'completed') {
      d.doneSetIds.push(p.setId);
      if (p.completedAt && (!d.completedAt || p.completedAt > d.completedAt)) d.completedAt = p.completedAt;
    }
    drafts.set(key, d);
  }
  return [...drafts.values()];
};

const inputsKey = (drafts: PlanPassageDraft[]) => JSON.stringify(toPassageInputs(drafts));
/** 这一项排不排进计划（一项练习都没有、也没做过的不排） */
const hasTasks = (d: PlanPassageDraft) => toPassageInputs([d]).length > 0 || d.doneSetIds.length > 0;

/**
 * 计划设置的「练习内容」（D77）：和新建计划页同一套——练什么 → 用哪些素材 → 怎么练，改完一起保存。
 * 计划里已有的素材带锁（去掉练习在「怎么练」里点 ✕，移出单词在「单词」页签）；新加的素材按所选练习排上，
 * 单词拼读的词收进计划（与新建同一套收词规则），没有题的保存后自动出题。没完成的练习按剩下的天数重新排。
 */
export const PlanMaterialsEditor: React.FC<PlanMaterialsEditorProps> = ({ plan, editable, onChanged }) => {
  const toast = useToast();
  const hasWords = plan.total_words > 0;
  const [candidates, setCandidates] = useState<PlanMaterialCandidates | null>(null);
  const [items, setItems] = useState<PlanPassage[] | null>(null);
  const [planBookIds, setPlanBookIds] = useState<number[]>([]);
  const [practices, setPractices] = useState<Practice[]>([]);
  const [addedKeys, setAddedKeys] = useState<string[]>([]);
  const [drafts, setDrafts] = useState<PlanPassageDraft[]>([]);
  const [saving, setSaving] = useState(false);
  /** 保存失败的原因：显示在保存条上面（表单内的失败不用轻提示，D83） */
  const [saveError, setSaveError] = useState<{ title: string; message: string } | null>(null);

  const load = useCallback(async () => {
    const [cands, tasks, books] = await Promise.all([
      passageService.getPlanMaterialCandidates({ planId: plan.id }),
      passageService.getPlanPassages(plan.id),
      studyService.getStudyPlanWordBooks(plan.id),
    ]);
    if (!cands.success) toast.showError('无法加载素材', cands.error);
    if (!tasks.success) toast.showError('无法加载计划里的练习', tasks.error);
    setCandidates(cands.success ? cands.data : { wordBooks: [], passages: [] });
    setItems(tasks.success ? tasks.data : []);
    setPlanBookIds(books.success ? books.data : []);
    setAddedKeys([]);
  }, [plan.id, toast]);
  useEffect(() => {
    void load();
  }, [load, plan.total_words, plan.total_passages, plan.completed_passages]);

  const materials = useMemo(() => (candidates ? materialsFrom(candidates) : []), [candidates]);
  const byKey = useMemo(() => new Map(materials.map((m) => [m.key, m])), [materials]);
  const savedDrafts = useMemo(() => (items ? toDrafts(items, byKey) : []), [items, byKey]);
  const savedPractices = useMemo(() => practicesOfPlan(hasWords, items ?? []), [hasWords, items]);
  // 数据到了：回到计划现在的样子
  useEffect(() => {
    setPractices(savedPractices);
    setDrafts(savedDrafts);
  }, [savedPractices, savedDrafts]);

  /** 计划里已有的素材：用到的词汇本 + 有练习的素材（带锁） */
  const inPlan = useMemo(
    () => new Set([...planBookIds.map((id) => `b${id}`).filter((k) => byKey.has(k)), ...savedDrafts.map(draftKey)]),
    [planBookIds, savedDrafts, byKey]
  );
  const selected = [...inPlan, ...addedKeys];
  const selectedMaterials = selected.map((k) => byKey.get(k)).filter((m): m is Material => Boolean(m));

  /** 不能在这里去掉的练习：已有单词；做过的练习 */
  const locked: Partial<Record<Practice, string>> = {};
  if (hasWords) locked.words = '计划里已有单词（移出单词在「单词」页签）';
  for (const d of savedDrafts) {
    for (const id of d.doneSetIds) {
      const mode = id === null ? 'read' : d.sets.find((s) => s.id === id)?.mode;
      if (mode) locked[mode as Practice] = '有做过的练习，不能去掉';
    }
  }

  const togglePractice = (p: Practice) => {
    const next = practices.includes(p) ? practices.filter((x) => x !== p) : [...practices, p];
    const existing = new Map(drafts.map((d) => [draftKey(d), d]));
    const nextDrafts: PlanPassageDraft[] = [];
    for (const key of selected) {
      const m = byKey.get(key);
      if (!m) continue;
      const d = existing.get(key);
      const adjusted = d ? adjustDraft(d, m, practices, next) : draftOf(m, next);
      if (adjusted && hasTasks(adjusted)) nextDrafts.push(adjusted);
    }
    // 保持原来的顺序，新出现的排在后面
    const order = drafts.map(draftKey);
    nextDrafts.sort((a, b) => (order.indexOf(draftKey(a)) + 1 || 1e9) - (order.indexOf(draftKey(b)) + 1 || 1e9));
    setPractices(next);
    setDrafts(nextDrafts);
  };

  const toggleMaterial = (key: string) => {
    if (inPlan.has(key)) return;
    if (addedKeys.includes(key)) {
      setAddedKeys(addedKeys.filter((k) => k !== key));
      setDrafts(drafts.filter((d) => draftKey(d) !== key));
      return;
    }
    const m = byKey.get(key);
    setAddedKeys([...addedKeys, key]);
    const d = m ? draftOf(m, practices) : null;
    if (d && hasTasks(d)) setDrafts([...drafts, d]);
  };

  const onArrangementChange = (next: PlanPassageDraft[]) => {
    const keys = next.map(draftKey);
    // 在安排里移除新加的素材 = 不加它
    setAddedKeys(addedKeys.filter((k) => keys.includes(k) || !drafts.some((d) => draftKey(d) === k)));
    setDrafts(next);
  };

  const wordsAfter = practices.includes('words');
  // 要收进来的词：新加单词拼读时用全部素材，否则只用新加的素材
  const newSources = wordsAfter ? wordSourcesOf(hasWords ? addedKeys.map((k) => byKey.get(k)).filter((m): m is Material => Boolean(m)) : selectedMaterials, practices) : { bookIds: [], passageIds: [] };
  const addsWords = newSources.bookIds.length + newSources.passageIds.length > 0;
  const tasks = toPassageInputs(drafts);
  const dirty = practices.join() !== savedPractices.join() || addedKeys.length > 0 || inputsKey(drafts) !== inputsKey(savedDrafts);
  const empty = !wordsAfter && tasks.length === 0;
  // 等着出题的练习出好了题：没有没保存的改动时重新读一次（「等待出题」变成可练）
  useOnJobFinished((job) => {
    if ((job.kind === 'question_set' || job.kind === 'plan_prepare') && !dirty && !saving) void load();
  });
  const pending = tasks.filter((t) => t.pending).length;

  const reset = () => {
    setPractices(savedPractices);
    setDrafts(savedDrafts);
    setAddedKeys([]);
  };

  const save = async () => {
    if (empty) return;
    setSaveError(null);
    setSaving(true);
    let summary: string | undefined;
    if (addsWords) {
      const added = await studyService.addPlanWordSources(plan.id, newSources);
      if (!added.success) {
        setSaving(false);
        setSaveError({ title: '无法把素材里的词加进计划', message: added.error });
        return;
      }
      // 素材里的词都已在计划里时加了 0 个：不提，接着保存练习
      if (added.data.addedWords > 0) summary = `加了 ${added.data.addedWords} 个词${added.data.endDate ? `，到 ${formatDate(added.data.endDate)} 结束` : ''}`;
    }
    // 等题的词汇本还没有练习载体：先准备好（出好的题挂在它上面）
    const ready: PlanPassageDraft[] = [];
    for (const d of drafts) {
      if (d.wordBookId && d.passageId === 0 && (d.pendingModes ?? []).length > 0) {
        const prepared = await passageService.prepareWordBookPractice(d.wordBookId);
        if (!prepared.success) {
          setSaving(false);
          setSaveError({ title: '无法保存练习内容', message: prepared.error });
          return;
        }
        ready.push({ ...d, passageId: prepared.data });
      } else ready.push(d);
    }
    const inputs = toPassageInputs(ready);
    const withWords = hasWords || addsWords;
    const result = await passageService.setPlanPassages({
      planId: plan.id,
      practiceContent: withWords ? (inputs.length > 0 ? 'both' : 'words') : 'passages',
      passages: inputs,
    });
    setSaving(false);
    if (!result.success) {
      setSaveError({ title: '无法保存练习内容', message: result.error });
      return;
    }
    toast.showSuccess('已更新练习内容', [summary, pending > 0 ? `${pending} 项练习在后台出题` : null].filter(Boolean).join('；') || '没完成的练习按剩下的天数重新排');
    // 保存后重新读一遍（回归 BUG05：基线没更新时一直算「有改动」，出好题后也不刷新）
    await Promise.all([onChanged(), load()]);
  };

  if (!candidates || !items) {
    return (
      <SettingsSection title="练习内容">
        <div className="space-y-2 p-4">
          <Skeleton className="h-16 w-full" />
          <Skeleton className="h-32 w-full" />
        </div>
      </SettingsSection>
    );
  }

  return (
    <SettingsSection title="练习内容">
      <SettingsRow label="练什么" columns>
        <PracticeCards value={practices} onToggle={togglePractice} disabled={!editable || saving} locked={locked} />
      </SettingsRow>
      <SettingsRow label="用哪些素材" description="计划里已有的素材带锁：去掉练习在下面点 ✕，移出单词在「单词」页签" columns>
        {practices.length === 0 ? (
          <p className="text-sm text-muted-foreground">先选好练什么</p>
        ) : (
          <MaterialList materials={materials} practices={practices} selected={selected} onToggle={toggleMaterial} locked={inPlan} disabled={!editable || saving} missingNote="（保存后自动出题）" />
        )}
      </SettingsRow>
      {drafts.length > 0 && (
        <SettingsRow label="怎么练" columns>
          <PlanPassagePicker items={drafts} onChange={onArrangementChange} candidates={null} hideAdd alignEnd disabled={!editable || saving} />
          {pending > 0 && <p className="text-sm text-muted-foreground">{pending} 项练习还没有题，保存后自动出题，出好自动排上</p>}
        </SettingsRow>
      )}
      {dirty && saveError && (
        <div className="px-4 pt-3">
          <InlineError title={saveError.title}>{saveError.message}</InlineError>
        </div>
      )}
      {dirty && (
        <div className="flex items-center gap-3 bg-accent/30 px-4 py-3">
          <p className="flex-1 text-sm">{empty ? '至少要练一样' : '保存后，没完成的练习按剩下的天数重新排'}</p>
          <Button variant="ghost" size="sm" onClick={reset} disabled={saving}>
            还原
          </Button>
          <Button size="sm" onClick={() => void save()} disabled={saving || empty}>
            {saving && <Loader2 className="animate-spin" />}
            保存
          </Button>
        </div>
      )}
    </SettingsSection>
  );
};
