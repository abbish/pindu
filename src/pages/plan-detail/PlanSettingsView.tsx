import React, { useEffect, useState } from 'react';
import { InlineError } from '@/components/InlineError';
import { Info, Loader2 } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Textarea } from '@/components/ui/textarea';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import { SettingsRow, SettingsSection } from '@/components/SettingsLayout/SettingsLayout';
import { PlanMaterialsEditor } from './PlanMaterialsEditor';
import { useToast } from '@/components/Toast/ToastContainer';
import { studyService } from '@/services/studyService';
import { formatDate, localToday } from '@/utils/datetime';
import { DEFAULT_DAYS, THOROUGH_DAYS, daysBetween, daysText, methodHint, periodEnd, planDays, reviewTail, spreadText } from '@/utils/planMethod';
import { STANDARD_DAYS_MAX, STANDARD_DAYS_MIN } from '@/utils/planParams';
import type { PlanPaceResult, StudyPlanWithProgress, UnifiedStudyPlanStatus } from '@/types';
import { PRACTICE_MODE_LABEL } from '@/types/study';

export interface PlanSettingsViewProps {
  /** 计划 */
  plan: StudyPlanWithProgress;
  /** 计划改动后刷新整页数据 */
  onChanged: () => Promise<void> | void;
  /** 正在后台排学习顺序 */
  ordering?: boolean;
}

const EDITABLE: UnifiedStudyPlanStatus[] = ['Draft', 'Pending', 'Active', 'Paused'];

const paceSummary = (r: PlanPaceResult) =>
  r.remainingNewWords === 0
    ? '没有还没学的新词'
    : `还没学的 ${r.remainingNewWords} 个新词 ${r.learningDays} 天学完${r.endDate ? `，预计 ${formatDate(r.endDate)} 结束` : ''}`;

/**
 * 计划「设置」页签（就地生效），与新建计划页同一个顺序（D77）：练习内容（练什么 → 用哪些素材 → 怎么练，PlanMaterialsEditor）；
 * 学习节奏——练习方法与计划天数（每天新词数、练习怎么分都由天数算出，只重排还没练过的）、学习顺序；名称与描述。删除只在页头 ⋯ 菜单里。
 */
export const PlanSettingsView: React.FC<PlanSettingsViewProps> = ({ plan, onChanged, ordering }) => {
  const toast = useToast();
  const editable = EDITABLE.includes(plan.unified_status as UnifiedStudyPlanStatus);
  const started = plan.unified_status === 'Active' || plan.unified_status === 'Paused';
  const hasWords = plan.total_words > 0;

  // 名称与描述
  const [name, setName] = useState(plan.name);
  const [description, setDescription] = useState(plan.description ?? '');
  const [savingInfo, setSavingInfo] = useState(false);
  useEffect(() => {
    setName(plan.name);
    setDescription(plan.description ?? '');
  }, [plan.name, plan.description]);
  const infoDirty = name.trim() !== plan.name || description.trim() !== (plan.description ?? '');

  const nameMissing = !name.trim();

  /** 保存失败的原因：留在对应那一段里（表单内的失败不用轻提示，D83） */
  const [infoError, setInfoError] = useState<string | null>(null);
  const [periodError, setPeriodError] = useState<string | null>(null);
  const saveInfo = async () => {
    if (nameMissing) return;
    setInfoError(null);
    setSavingInfo(true);
    const result = await studyService.updateStudyPlanBasicInfo(plan.id, { name: name.trim(), description: description.trim() });
    setSavingInfo(false);
    if (!result.success) {
      setInfoError(result.error);
      return;
    }
    toast.showSuccess('已保存计划信息');
    await onChanged();
  };

  // 练习方法与计划天数（D72 / D77）：换方法时同时选新方法的天数，一起应用
  const currentDays = planDays(plan);
  const [pendingMode, setPendingMode] = useState<'standard' | 'thorough' | null>(null);
  const mode = pendingMode ?? plan.practice_mode;
  const [days, setDays] = useState(currentDays);
  const [savingPeriod, setSavingPeriod] = useState(false);
  useEffect(() => {
    setPendingMode(null);
    setDays(currentDays);
  }, [currentDays, plan.practice_mode]);
  const chooseMode = (m: 'standard' | 'thorough') => {
    if (m === plan.practice_mode) {
      setPendingMode(null);
      setDays(currentDays);
      return;
    }
    setPendingMode(m);
    // 长期记忆只有固定周期：取不短于现在的那一档；标准沿用现在的天数
    const next = m === 'thorough' ? (THOROUGH_DAYS.find((o) => o.days >= currentDays)?.days ?? DEFAULT_DAYS.thorough) : currentDays || DEFAULT_DAYS.standard;
    setDays(next);
  };
  const resetPeriod = () => {
    setPendingMode(null);
    setDays(currentDays);
  };
  const periodDirty = pendingMode !== null || days !== currentDays;
  const start = plan.start_date ?? '';
  const newEnd = start ? periodEnd(start, days) : '';
  const tail = reviewTail(mode, days);

  const applyPeriod = async () => {
    setPeriodError(null);
    setSavingPeriod(true);
    const result = await studyService.setPlanPeriod(plan.id, days, pendingMode ?? undefined);
    setSavingPeriod(false);
    if (!result.success) {
      setPeriodError(result.error);
      return;
    }
    toast.showSuccess(pendingMode ? `已改为「${PRACTICE_MODE_LABEL[pendingMode]}」· ${daysText(pendingMode, days)}` : `已改为 ${daysText(mode, days)}`, paceSummary(result.data));
    setPendingMode(null);
    await onChanged();
  };

  // 学习顺序：还没学的词按从易到难重新排（后台任务，进度显示在页头下面）
  const [startingOrder, setStartingOrder] = useState(false);
  const reorder = async () => {
    setStartingOrder(true);
    const result = await studyService.startStudyPlanOrdering(plan.id);
    setStartingOrder(false);
    if (!result.success) toast.showError('无法开始安排学习顺序', result.error);
  };

  return (
    <div className="flex w-full flex-col gap-8">
      {!editable && (
        <p className="flex items-start gap-2 rounded-lg bg-muted/60 px-3 py-2 text-sm text-muted-foreground">
          <Info className="mt-0.5 size-4 shrink-0" />
          计划已结束，重新学习后才能修改
        </p>
      )}

      <PlanMaterialsEditor plan={plan} editable={editable} onChanged={onChanged} />

      <SettingsSection title="学习节奏">
        {hasWords && (
          <SettingsRow label="练习方法" description={plan.practice_mode === 'sprint' ? `${methodHint('sprint')}（不能换）` : methodHint(mode)}>
            {plan.practice_mode !== 'sprint' && (
              <ToggleGroup
                type="single"
                value={mode}
                onValueChange={(v) => v && chooseMode(v as 'standard' | 'thorough')}
                className="rounded-lg bg-muted p-0.5"
                disabled={!editable || savingPeriod}
                aria-label="练习方法"
              >
                {(['standard', 'thorough'] as const).map((m) => (
                  <ToggleGroupItem key={m} value={m} className="h-8 rounded-md px-3 data-[state=on]:bg-background data-[state=on]:shadow-sm">
                    {PRACTICE_MODE_LABEL[m]}
                  </ToggleGroupItem>
                ))}
              </ToggleGroup>
            )}
          </SettingsRow>
        )}
        <SettingsRow
          label={mode === 'thorough' ? '周期' : mode === 'sprint' ? '哪天学' : '日期'}
          description={
            !start
              ? undefined
              : mode === 'sprint'
                ? `${formatDate(start)}，一天学完，不安排复习`
                : `${formatDate(start)} 开始，到 ${formatDate(newEnd)} 结束，共 ${days} 天${hasWords && tail > 0 ? `，最后 ${tail} 天${mode === 'thorough' ? '按记忆曲线巩固' : '只复习'}` : ''}`
          }
          htmlFor={mode === 'standard' ? 'ps-end' : undefined}
        >
          {mode === 'standard' && start ? (
            <div className="flex items-center gap-2">
              <span className="text-sm text-muted-foreground tabular-nums">{formatDate(start)} 到</span>
              <Input
                id="ps-end"
                type="date"
                min={start > localToday() ? start : localToday()}
                max={periodEnd(start, STANDARD_DAYS_MAX)}
                value={newEnd}
                onChange={(e) => e.target.value && setDays(Math.max(STANDARD_DAYS_MIN, daysBetween(start, e.target.value)))}
                disabled={!editable || savingPeriod}
                className="w-44 tabular-nums"
                aria-label="结束日期"
              />
            </div>
          ) : mode === 'thorough' ? (
            <ToggleGroup
              type="single"
              value={String(days)}
              onValueChange={(v) => v && setDays(Number(v))}
              className="rounded-lg bg-muted p-0.5"
              disabled={!editable || savingPeriod}
              aria-label="周期"
            >
              {THOROUGH_DAYS.map((o) => (
                <ToggleGroupItem key={o.days} value={String(o.days)} className="h-8 rounded-md px-3 data-[state=on]:bg-background data-[state=on]:shadow-sm">
                  {o.label}
                </ToggleGroupItem>
              ))}
            </ToggleGroup>
          ) : null}
        </SettingsRow>
        {periodDirty && periodError && (
          <div className="px-4 pt-3">
            <InlineError title="无法调整计划天数">{periodError}</InlineError>
          </div>
        )}
        {periodDirty ? (
          <div className="flex items-center gap-3 bg-accent/30 px-4 py-3">
            <p className="flex-1 text-sm">
              {pendingMode ? `改为「${PRACTICE_MODE_LABEL[pendingMode]}」· ${daysText(pendingMode, days)}` : `${daysText(mode, currentDays)} → ${daysText(mode, days)}`}，还没学的词和没做的练习{started ? '从今天起' : ''}重新排
            </p>
            <Button variant="ghost" size="sm" onClick={() => (resetPeriod(), setPeriodError(null))} disabled={savingPeriod}>
              还原
            </Button>
            <Button size="sm" onClick={applyPeriod} disabled={savingPeriod}>
              {savingPeriod && <Loader2 className="animate-spin" />}
              应用
            </Button>
          </div>
        ) : (
          (hasWords || plan.total_passages > 0) && (
            <SettingsRow
              label="现在的安排"
              description={[
                hasWords && plan.daily_new_words ? `每天约 ${plan.daily_new_words} 个新词` : null,
                plan.total_passages > 0 ? `做题与朗读${spreadText(plan.passage_per_day, plan.passage_interval_days)}` : null,
              ]
                .filter(Boolean)
                .join(' · ')}
            />
          )
        )}
        {hasWords && (
          <SettingsRow label="学习顺序" description="把还没学的词按拼读规律从易到难重新排">
            <Button variant="outline" size="sm" onClick={reorder} disabled={!editable || ordering || startingOrder}>
              {(ordering || startingOrder) && <Loader2 className="animate-spin" />}
              {ordering ? '正在安排…' : '从易到难重新排'}
            </Button>
          </SettingsRow>
        )}
      </SettingsSection>

      <SettingsSection title="基本信息">
        <SettingsRow label="计划名称" htmlFor="ps-name" columns>
          <Input id="ps-name" value={name} onChange={(e) => setName(e.target.value)} maxLength={100} aria-invalid={nameMissing} />
          {nameMissing && <p className="text-sm text-destructive">请填写计划名称</p>}
        </SettingsRow>
        <SettingsRow label="描述" htmlFor="ps-desc" columns>
          <Textarea id="ps-desc" value={description} onChange={(e) => setDescription(e.target.value)} placeholder="学习目标或备注" className="min-h-16 resize-none" />
        </SettingsRow>
        {infoDirty && infoError && (
          <div className="px-4 pt-3">
            <InlineError title="无法保存计划信息">{infoError}</InlineError>
          </div>
        )}
        {infoDirty && (
          // 与「练习内容」「学习节奏」同一个样式的保存条（D83）
          <div className="flex items-center gap-3 bg-accent/30 px-4 py-3">
            <p className="flex-1 text-sm">名称和描述改了还没保存</p>
            <Button
              variant="ghost"
              size="sm"
              onClick={() => {
                setName(plan.name);
                setDescription(plan.description ?? '');
                setInfoError(null);
              }}
              disabled={savingInfo}
            >
              还原
            </Button>
            <Button size="sm" onClick={saveInfo} disabled={savingInfo || nameMissing}>
              {savingInfo && <Loader2 className="animate-spin" />}
              保存
            </Button>
          </div>
        )}
      </SettingsSection>

    </div>
  );
};
