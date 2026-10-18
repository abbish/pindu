import React, { useCallback, useEffect, useMemo, useState } from 'react';
import { Loader2, Plus } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Skeleton } from '@/components/ui/skeleton';
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import { useToast } from '@/components/Toast/ToastContainer';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle } from '@/components/ui/alert-dialog';
import { InlineError } from '@/components/InlineError';
import { jobErrorText } from '@/components/Jobs';
import { MaterialList, PracticeCards } from '@/components/PlanMaterials';
import { PlanPassagePicker, draftKey, spreadTasks, taskDayNotes, toPassageInputs, type PlanPassageDraft } from '@/components/PlanPassagePicker';
import { studyService } from '@/services/studyService';
import { passageService } from '@/services/passageService';
import { useOnJobFinished } from '@/hooks/useJobs';
import { useMaterialSettings } from '@/hooks/useMaterialSettings';
import { useToday } from '@/hooks/useToday';
import { CONSOLIDATION_DAYS, STANDARD_DAYS_MAX, STANDARD_DAYS_MIN, estimatePlan, standardReviewTail } from '@/utils/planParams';
import { DEFAULT_DAYS, PRACTICE_METHODS, THOROUGH_DAYS, daysBetween } from '@/utils/planMethod';
import { addLocalDays, formatDate } from '@/utils/datetime';
import type { Job } from '@/types/job';
import type { PracticeMode, StudyPlanAIResult } from '@/types';
import type { PlanMaterialCandidates } from '@/types/passage';
import { PLANS_CHANGED_EVENT, type NavigateFn } from '@/navigation';
import { autoPlanName, draftOf, materialsFrom, relevant, taskPractices, wordSourcesOf, type DraftOverride, type Material, type Practice } from './materials';

export interface CreatePlanDialogProps {
  onClose: () => void;
  /** 去新建素材、看建好的计划 */
  onNavigate?: NavigateFn;
}

/** 学习顺序：从易到难（AI 按拼读规律排）/ 按素材里的顺序 */
type OrderMode = 'easy' | 'book';

/**
 * 新建学习计划（D69，D83 起是大弹窗）：在任何页面打开（计划页、首页、日历），建好关掉弹窗、留在原处，计划出现在「创建中」，
 * 起名字、排顺序、出题在后台做。先选练什么（单词拼读 / 阅读理解 / 听力理解 / 词汇理解 / 朗读跟读），再选素材（词汇本、短文、场景片段平等，多选）；
 * 做题与朗读按素材排成练习（一篇可排几项，缺题的就地出题）；单词拼读的词来自所选素材里的词。
 */
export const CreatePlanDialog: React.FC<CreatePlanDialogProps> = ({ onClose, onNavigate }) => {
  const toast = useToast();
  const [practices, setPractices] = useState<Practice[]>([]);
  const [candidates, setCandidates] = useState<PlanMaterialCandidates | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  /** 所选素材（选择顺序） */
  const [selectedKeys, setSelectedKeys] = useState<string[]>([]);
  /** 安排：用户调过的顺序与每个素材选的题（换练什么时重置为默认） */
  const [order, setOrder] = useState<string[]>([]);
  const [setOverrides, setSetOverrides] = useState<Record<string, DraftOverride>>({});
  /** 练习方法（D70 / D72）：决定整个计划怎么排；新计划默认标准 */
  const [chosenMode, setPracticeMode] = useState<PracticeMode>('standard');
  /** 日期（D78）：标准选一个日期范围；突击就是一天（选哪天）；长期记忆选开始日 + 固定周期。每天新词数、练习怎么排都由它算出 */
  const today = useToday();
  const [startDate, setStartDate] = useState(today);
  const [endDate, setEndDate] = useState(addLocalDays(today, DEFAULT_DAYS.standard - 1));
  const [cycleDays, setCycleDays] = useState(DEFAULT_DAYS.thorough);
  const materialSettings = useMaterialSettings();
  /** 单词的学习顺序用「设置 → 素材与计划」的默认（建好后可在计划设置里重排） */
  const orderMode: OrderMode = materialSettings?.planAiOrder === false ? 'book' : 'easy';
  const chooseMode = (mode: PracticeMode) => setPracticeMode(mode);
  /** 改开始日：标准的结束日跟着保持原来的天数 */
  const changeStart = (value: string) => {
    if (!value) return;
    const keep = daysBetween(startDate, endDate);
    setStartDate(value);
    if (keep > 0) setEndDate(addLocalDays(value, keep - 1));
  };
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [preview, setPreview] = useState<StudyPlanAIResult | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);
  const [previewError, setPreviewError] = useState<string | null>(null);

  // 候选素材：相关度按所选词汇本算；列表顺序以第一次加载为准，之后只更新内容（免得勾选时列表跳动）
  const selectedBookIds = selectedKeys.filter((k) => k.startsWith('b')).map((k) => Number(k.slice(1)));
  const bookKey = selectedBookIds.join(',');
  const loadCandidates = useCallback(async () => {
    const result = await passageService.getPlanMaterialCandidates({ bookIds: bookKey ? bookKey.split(',').map(Number) : [] });
    if (!result.success) {
      setLoadError(result.error);
      return;
    }
    setLoadError(null);
    setCandidates((prev) => {
      if (!prev) return result.data;
      const rank = new Map(prev.passages.map((p, i) => [p.passage.id, i]));
      const passages = [...result.data.passages].sort((a, b) => (rank.get(a.passage.id) ?? 1e9) - (rank.get(b.passage.id) ?? 1e9));
      return { ...result.data, passages };
    });
  }, [bookKey]);
  useEffect(() => {
    void loadCandidates();
  }, [loadCandidates]);

  const materials = useMemo(() => (candidates ? materialsFrom(candidates) : []), [candidates]);
  const byKey = useMemo(() => new Map(materials.map((m) => [m.key, m])), [materials]);
  const selected = selectedKeys.map((k) => byKey.get(k)).filter((m): m is Material => Boolean(m));
  const withWords = practices.includes('words');
  /** 练习方法只管单词拼读：不练单词时按标准（选日期范围）排做题与朗读 */
  const practiceMode: PracticeMode = withWords ? chosenMode : 'standard';
  const sprint = practiceMode === 'sprint';
  const planDays = practiceMode === 'sprint' ? 1 : practiceMode === 'thorough' ? cycleDays : daysBetween(startDate, endDate);
  /** 开始日不早于今天、最多一年后；天数 1–365 */
  const latestStart = addLocalDays(today, 365);
  const datesValid = startDate >= today && startDate <= latestStart && planDays >= STANDARD_DAYS_MIN && planDays <= STANDARD_DAYS_MAX;
  const tasksOn = taskPractices(practices).length > 0;

  // 安排：调过顺序的在前（按调过的顺序），其余按选择顺序
  const drafts: PlanPassageDraft[] = useMemo(() => {
    const keys = [...order.filter((k) => selectedKeys.includes(k)), ...selectedKeys.filter((k) => !order.includes(k))];
    return keys
      .map((k) => {
        const m = byKey.get(k);
        return m ? draftOf(m, practices, setOverrides[k]) : null;
      })
      .filter((d): d is PlanPassageDraft => d !== null);
  }, [order, selectedKeys, byKey, practices, setOverrides]);
  const passageInputs = toPassageInputs(drafts);
  const unscheduled = drafts.filter((d) => toPassageInputs([d]).length === 0).length;
  const pendingCount = passageInputs.filter((t) => t.pending).length;
  const wordSources = wordSourcesOf(selected, practices);
  const hasWordSources = wordSources.bookIds.length + wordSources.passageIds.length > 0;

  // 别处出好了这些素材的题（任务链接到短文或词汇本）：刷新候选，这一项回到默认安排（会排上新出的题）
  const jobOf = (j: Job, d: PlanPassageDraft) => {
    const params = j.link?.params as { passageId?: number; id?: number } | undefined;
    return j.kind === 'question_set' && (d.wordBookId ? j.link?.page === 'wordbook-detail' && params?.id === d.wordBookId : params?.passageId === d.passageId);
  };
  useOnJobFinished((job) => {
    if (job.kind !== 'question_set') return;
    const d = drafts.find((x) => jobOf(job, x));
    if (!d) return;
    if (job.status === 'succeeded') {
      // 出好题：这一项回到默认安排（会排上新出的题）
      setSetOverrides((o) => {
        const next = { ...o };
        delete next[draftKey(d)];
        return next;
      });
      void loadCandidates();
    } else if (job.status === 'failed') {
      toast.showError(`「${d.title}」没能出题`, jobErrorText(job));
    }
  });

  // 单词拼读的即时预览：素材或每天新词数变化后 200ms 请求一次
  const sourcesKey = JSON.stringify(wordSources);
  useEffect(() => {
    if (!withWords || !hasWordSources) {
      setPreview(null);
      setPreviewError(null);
      setPreviewLoading(false);
      return;
    }
    let stale = false;
    setPreviewLoading(true);
    const timer = window.setTimeout(async () => {
      const result = await passageService.previewPlanMaterials(JSON.parse(sourcesKey), { planDays, practiceMode, startDate });
      if (stale) return;
      setPreviewLoading(false);
      if (result.success) {
        setPreview(result.data);
        setPreviewError(null);
      } else {
        setPreview(null);
        setPreviewError(result.error);
      }
    }, 200);
    return () => {
      stale = true;
      window.clearTimeout(timer);
    };
  }, [withWords, hasWordSources, sourcesKey, planDays, practiceMode, startDate]);

  const togglePractice = (p: Practice) => {
    const next = practices.includes(p) ? practices.filter((x) => x !== p) : [...practices, p];
    setPractices(next);
    // 已选的素材里和新的练什么不再相关的去掉；每个素材选的题回到默认
    setSelectedKeys((keys) => keys.filter((k) => {
      const m = byKey.get(k);
      return m ? relevant(m, next) : false;
    }));
    setSetOverrides({});
  };
  const toggleMaterial = (key: string) => setSelectedKeys((keys) => (keys.includes(key) ? keys.filter((k) => k !== key) : [...keys, key]));

  const onArrangementChange = (next: PlanPassageDraft[]) => {
    const keys = next.map(draftKey);
    // 在安排里移除 = 取消选这个素材（只练单词拼读的素材保留）
    const removed = drafts.map(draftKey).filter((k) => !keys.includes(k));
    if (removed.length > 0) setSelectedKeys((ks) => ks.filter((k) => !removed.includes(k)));
    setOrder(keys);
    setSetOverrides((o) => ({ ...o, ...Object.fromEntries(next.map((d) => [draftKey(d), { setIds: d.setIds, pendingModes: d.pendingModes ?? [] }])) }));
  };

  /** 名字和说明建好后由 AI 起（D78）；在那之前先用按素材起的名字 */
  const planName = autoPlanName(selected) || '学习计划';
  const meta = preview?.planMetadata;
  // 「几天学完」算出来的安排（与后端一致）：单词每天几个、做题与朗读怎么分
  const spread = spreadTasks(passageInputs.length, planDays);
  const dailyWords = preview?.dailyPlans[0]?.words.length ?? 0;
  const learningDays = preview?.dailyPlans.length ?? 0;
  const minutes = meta ? estimatePlan(meta.totalWords, Math.max(1, dailyWords), '', practiceMode).minutesPerDay : 0;
  const taskDays = passageInputs.length > 0 ? (Math.ceil(passageInputs.length / spread.perDay) - 1) * spread.interval + 1 : 0;
  const span = Math.max(withWords ? learningDays : 0, taskDays);
  const parts = [
    withWords && meta ? `${meta.totalWords} 个词（每天约 ${dailyWords} 个）` : null,
    passageInputs.length > 0 ? `${passageInputs.length} 项练习（${spread.perDay > 1 ? `每天 ${spread.perDay} 项` : spread.interval === 1 ? '每天一项' : `每 ${spread.interval} 天一项`}）` : null,
  ].filter(Boolean);
  const thorough = withWords && practiceMode === 'thorough';
  const tail = standardReviewTail(planDays);
  const endText = formatDate(addLocalDays(startDate, Math.max(span, planDays) - 1));
  const perDayText = withWords && minutes ? ` · 每天约 ${minutes} 分钟` : '';
  const summary =
    parts.length === 0
      ? ''
      : sprint
        ? `${startDate === today ? '今天' : formatDate(startDate)}一天学完：${parts.join('、')}，学完不安排复习`
        : thorough
          ? `前 ${span} 天学新内容：${parts.join('、')}，之后 ${CONSOLIDATION_DAYS} 天按记忆曲线复习${perDayText}${learningDays > planDays - CONSOLIDATION_DAYS ? '（每天最多 50 个新词）' : ''}`
          : `${parts.join('、')}${withWords && tail > 0 ? `，最后 ${tail} 天只复习` : ''}，${endText}结束${perDayText}`;
  const wordsReady = !withWords || (hasWordSources && Boolean(meta));
  const hasContent = (withWords && hasWordSources) || passageInputs.length > 0;
  const canCreate = !saving && hasContent && wordsReady && datesValid;

  const create = async () => {
    if (!canCreate) return;
    setError(null);
    setSaving(true);
    // 等题的词汇本还没有练习载体：先逐个准备好（出好的题挂在它上面），再排任务
    const ready: PlanPassageDraft[] = [];
    for (const d of drafts) {
      if (d.wordBookId && d.passageId === 0 && (d.pendingModes ?? []).length > 0) {
        const prepared = await passageService.prepareWordBookPractice(d.wordBookId);
        if (!prepared.success) {
          setSaving(false);
          setError(prepared.error);
          return;
        }
        ready.push({ ...d, passageId: prepared.data });
      } else {
        ready.push(d);
      }
    }
    const tasks = toPassageInputs(ready);
    const result = await passageService.createPlanFromMaterials({
      name: planName,
      description: '',
      wordSources: withWords ? wordSources : { bookIds: [], passageIds: [] },
      dailyNewWords: 0,
      passages: tasks,
      practiceMode: withWords ? practiceMode : 'standard',
      planDays,
      startDate,
    });
    if (!result.success) {
      setSaving(false);
      setError(result.error);
      return;
    }
    if (withWords && orderMode === 'easy') {
      const started = await studyService.startStudyPlanOrdering(result.data);
      if (!started.success) toast.showWarning('没能开始安排学习顺序', `计划先按素材里的顺序安排。${started.error}`);
    }
    // 留在原处：计划列表、首页、日历收到通知后刷新；提示里可以直接打开这个计划
    window.dispatchEvent(new Event(PLANS_CHANGED_EVENT));
    const planId = result.data;
    toast.showToast({
      type: 'success',
      title: '已创建学习计划',
      message: 'AI 正在起名字、排学习顺序，好了就能开始',
      action: { label: '查看', onClick: () => onNavigate?.('plan-detail', { planId }) },
    });
    onClose();
  };

  /** 关闭：选过东西时先确认（没提交的改动不悄悄丢掉） */
  const [confirmClose, setConfirmClose] = useState(false);
  const requestClose = () => {
    if (saving) return;
    if (practices.length > 0 || selectedKeys.length > 0) setConfirmClose(true);
    else onClose();
  };
  /** 去别处新建素材：先关掉弹窗 */
  const goCreate = (go: () => void) => {
    onClose();
    go();
  };

  const segmented = 'w-full rounded-lg bg-muted p-0.5';
  const segment = 'h-8 flex-1 rounded-md data-[state=on]:bg-background data-[state=on]:shadow-sm';
  let step = 0;
  const section = (title: string, children: React.ReactNode) => (
    <section className="space-y-4">
      <h2 className="flex items-center gap-2 text-[15px] font-semibold">
        <span className="flex size-5 items-center justify-center rounded-full bg-muted text-xs text-muted-foreground tabular-nums">{++step}</span>
        {title}
      </h2>
      <div className="space-y-5 pl-7">{children}</div>
    </section>
  );
  /** 选项下面一行：这个选择的结果 */
  const outcome = (children: React.ReactNode) => <p className="text-sm text-muted-foreground">{children}</p>;

  return (
    <Dialog open onOpenChange={(open) => !open && requestClose()}>
      <DialogContent className="flex h-[min(860px,90vh)] flex-col gap-0 p-0 sm:max-w-4xl" onEscapeKeyDown={(e) => saving && e.preventDefault()}>
        <DialogHeader className="border-b px-6 py-4">
          <DialogTitle>新建学习计划</DialogTitle>
          <DialogDescription>选好练什么、用哪些素材和日期；名字和说明建好后由 AI 起，之后可以改</DialogDescription>
        </DialogHeader>
        <div className="min-h-0 flex-1 overflow-y-auto px-6 py-5">
        {loadError && !candidates ? (
          <InlineError title="无法加载素材">
            {loadError}
            <Button variant="outline" size="sm" className="ml-2" onClick={() => void loadCandidates()}>
              重试
            </Button>
          </InlineError>
        ) : (
        <div className="flex flex-col gap-8">
          {section(
            '练什么',
            <PracticeCards value={practices} onToggle={togglePractice} disabled={saving} />
          )}

          {section(
            '用哪些素材',
            practices.length === 0 ? (
              outcome('先选好练什么')
            ) : !candidates ? (
              <div className="space-y-2">
                {[0, 1, 2].map((i) => (
                  <Skeleton key={i} className="h-14 w-full" />
                ))}
              </div>
            ) : materials.filter((m) => relevant(m, practices)).length === 0 ? (
              <div className="flex flex-col items-center gap-2 rounded-lg border border-dashed px-6 py-8 text-center">
                <p className="text-sm text-muted-foreground">还没有能做这些练习的素材</p>
                <div className="flex gap-2">
                  {withWords && (
                    <Button size="sm" variant="outline" onClick={() => goCreate(() => onNavigate?.('wordbooks'))}>
                      <Plus />
                      去新建词汇本
                    </Button>
                  )}
                  {taskPractices(practices).length > 0 && (
                    <Button size="sm" variant="outline" onClick={() => goCreate(() => onNavigate?.('create-passage', {}))}>
                      <Plus />
                      去新建短文
                    </Button>
                  )}
                </div>
              </div>
            ) : (
              <div className="space-y-2">
                <MaterialList materials={materials} practices={practices} selected={selectedKeys} onToggle={toggleMaterial} disabled={saving} missingNote="（建好后自动出题）" />
                {outcome(selected.length > 0 ? `已选 ${selected.length} 个素材` : '可以多选')}
              </div>
            )
          )}

          {tasksOn &&
            drafts.length > 0 &&
            section(
              '怎么练',
              <div className="space-y-2">
                <PlanPassagePicker
                  items={drafts}
                  onChange={onArrangementChange}
                  candidates={null}
                  notes={taskDayNotes(drafts, spread.interval, spread.perDay)}
                  hideAdd
                  disabled={saving}
                />
                {pendingCount > 0 && outcome(`${pendingCount} 项练习还没有题，建好计划后自动出题，出好自动排上`)}
                {unscheduled > 0 && outcome(`${unscheduled} 个素材没有安排练习，不会排进计划`)}
              </div>
            )}

          {(withWords || tasksOn) &&
            selected.length > 0 &&
            section(
              '怎么学',
              <>
                {withWords && (
                  <div className="space-y-2">
                    <Label>练习方法</Label>
                    <RadioGroup value={practiceMode} onValueChange={(v) => chooseMode(v as PracticeMode)} disabled={saving} aria-label="练习方法" className="grid grid-cols-3">
                      {PRACTICE_METHODS.map((o) => (
                        <Label key={o.value} className="flex cursor-default items-start gap-3 rounded-lg border p-3 font-normal has-[[data-state=checked]]:border-primary/60 has-[[data-state=checked]]:bg-accent/30">
                          <RadioGroupItem value={o.value} className="mt-0.5" />
                          <span className="space-y-0.5">
                            <span className="block text-sm font-medium">{o.label}</span>
                            <span className="block text-xs text-muted-foreground">{o.hint}</span>
                          </span>
                        </Label>
                      ))}
                    </RadioGroup>
                  </div>
                )}
                <div className="space-y-2">
                  {practiceMode === 'standard' ? (
                    <>
                      <Label htmlFor="plan-start">日期</Label>
                      <div className="flex items-center gap-2">
                        <Input id="plan-start" type="date" min={today} max={latestStart} value={startDate} onChange={(e) => changeStart(e.target.value)} disabled={saving} className="w-44 tabular-nums" />
                        <span className="text-sm text-muted-foreground">到</span>
                        <Input type="date" min={startDate} value={endDate} onChange={(e) => e.target.value && setEndDate(e.target.value)} disabled={saving} className="w-44 tabular-nums" aria-label="结束日期" />
                        {planDays > 0 && <span className="text-sm text-muted-foreground tabular-nums">共 {planDays} 天</span>}
                      </div>
                    </>
                  ) : (
                    <>
                      <Label htmlFor="plan-start">{sprint ? '哪天学' : '从哪天开始'}</Label>
                      <Input id="plan-start" type="date" min={today} max={latestStart} value={startDate} onChange={(e) => changeStart(e.target.value)} disabled={saving} className="w-44 tabular-nums" />
                    </>
                  )}
                  {thorough && (
                    <ToggleGroup type="single" value={String(cycleDays)} onValueChange={(v) => v && setCycleDays(Number(v))} className={segmented} aria-label="周期" disabled={saving}>
                      {THOROUGH_DAYS.map((o) => (
                        <ToggleGroupItem key={o.days} value={String(o.days)} className={segment}>
                          {o.label}
                        </ToggleGroupItem>
                      ))}
                    </ToggleGroup>
                  )}
                  {!datesValid && <p className="text-sm text-destructive">{startDate < today ? '开始日期不能早于今天' : startDate > latestStart ? '开始日期最多选一年以后' : '结束日期要在开始日期之后，最长一年'}</p>}
                  {withWords && !hasWordSources ? (
                    outcome('所选素材里还没有词，单词拼读没有可学的词')
                  ) : withWords && previewError ? (
                    <p className="text-sm text-destructive">{previewError}</p>
                  ) : withWords && !meta ? (
                    <Skeleton className="h-5 w-80" />
                  ) : (
                    outcome(
                      <>
                        {summary}
                        {previewLoading && <Loader2 className="ml-1.5 inline size-3.5 animate-spin" />}
                      </>
                    )
                  )}
                </div>
              </>
            )}

        </div>
        )}
        </div>

        <DialogFooter className="flex-col items-stretch gap-3 border-t px-6 py-4 sm:flex-col">
          {error && <InlineError title="无法创建计划">{error}</InlineError>}
          <div className="flex items-center justify-end gap-2">
            <Button variant="outline" onClick={requestClose} disabled={saving}>
              取消
            </Button>
            <Button onClick={() => void create()} disabled={!canCreate}>
              {saving && <Loader2 className="animate-spin" />}
              {saving ? '正在创建…' : '创建计划'}
            </Button>
          </div>
        </DialogFooter>

        <AlertDialog open={confirmClose} onOpenChange={setConfirmClose}>
          <AlertDialogContent>
            <AlertDialogHeader>
              <AlertDialogTitle>放弃新建这个计划？</AlertDialogTitle>
              <AlertDialogDescription>已经选好的练习和素材不会保存。</AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel>继续填写</AlertDialogCancel>
              <AlertDialogAction onClick={onClose}>放弃</AlertDialogAction>
            </AlertDialogFooter>
          </AlertDialogContent>
        </AlertDialog>
      </DialogContent>
    </Dialog>
  );
};
