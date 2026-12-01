import React, { useState } from 'react';
import { Backpack, Briefcase, School, UserRound } from 'lucide-react';
import { cn } from '@/lib/utils';
import { Input } from '@/components/ui/input';
import { Skeleton } from '@/components/ui/skeleton';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import { InlineError } from '@/components/InlineError';
import { promptProfileService, type PromptProfile } from '@/services/promptProfileService';
import { ChoiceContent, choiceCardClass, choiceGridClass, SetupField, SetupFrame, type SetupFrameProps } from './SetupFrame';

type Preset = 'primary' | 'secondary' | 'adult';

const PRESETS: { value: Preset; label: string; icon: React.ElementType }[] = [
  { value: 'primary', label: '小学生', icon: Backpack },
  { value: 'secondary', label: '中学生', icon: School },
  { value: 'adult', label: '成人', icon: Briefcase },
];

/** 档案里的学习者 → 三个预设（初中、高中都算中学生） */
const presetOf = (learner: string): Preset => (learner === 'adult' ? 'adult' : learner === 'primary' ? 'primary' : 'secondary');

export interface LearnerStepProps extends Pick<SetupFrameProps, 'onBack' | 'backLabel' | 'hideSkip' | 'onLater'> {
  /** 设过学习者档案：按档案预选，否则不预选 */
  learnerSet: boolean;
  /** 学习者档案（进入向导时读好） */
  profile: PromptProfile | null;
  loadError: string | null;
  /** 保存后的档案（回到这一屏时显示最新的） */
  onSaved: (profile: PromptProfile) => void;
  onNext: () => void;
}

/** 你是谁：老师怎么称呼你 + 点选身份（套用学习者预设，所有 AI 讲解按它调整），点了就保存并滑到下一屏 */
export const LearnerStep: React.FC<LearnerStepProps> = ({ learnerSet, profile, loadError, onSaved, onNext, ...frame }) => {
  const [choice, setChoice] = useState<Preset | ''>(() => (learnerSet && profile ? presetOf(profile.learner) : ''));
  const [name, setName] = useState(() => profile?.learnerName ?? '');
  const [touched, setTouched] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<{ title: string; message?: string } | null>(null);

  // 档案晚于这一屏读到时补上默认值（用户已经动过就不覆盖）
  const shownName = touched ? name : (profile?.learnerName ?? name);
  const shownChoice = choice || (learnerSet && profile ? presetOf(profile.learner) : '');

  /** 保存身份与称呼，然后进入下一屏（点身份卡片就做这一步） */
  const save = async (chosen: Preset) => {
    if (!profile || saving) return;
    setSaving(true);
    setError(null);
    let current = profile;
    if (!learnerSet || chosen !== presetOf(profile.learner)) {
      const applied = await promptProfileService.applyPreset(chosen);
      if (!applied.success) {
        setSaving(false);
        setError({ title: '无法保存学习者', message: applied.error });
        return;
      }
      current = applied.data;
    }
    const trimmed = shownName.trim();
    if (trimmed !== current.learnerName) {
      const saved = await promptProfileService.updateProfile({ ...current, learnerName: trimmed });
      if (!saved.success) {
        setSaving(false);
        onSaved(current);
        setError({ title: '无法保存称呼', message: saved.error });
        return;
      }
      current = { ...current, learnerName: trimmed };
    }
    onSaved(current);
    // 保持转圈直到滑走，不闪回「继续」
    onNext();
  };

  return (
    <SetupFrame
      {...frame}
      icon={<UserRound />}
      title="介绍一下你自己"
      description="AI 老师会按你的情况讲解"
      primary={shownChoice ? { label: '继续', onClick: () => void save(shownChoice), busy: saving, disabled: !profile } : { label: '跳过', onClick: onNext, skip: true }}
    >
      {loadError ? (
        <InlineError title="无法读取学习者设置">{loadError}</InlineError>
      ) : !profile ? (
        <Skeleton className="h-52 rounded-xl" />
      ) : (
        <div className="flex flex-col gap-6">
          <SetupField label="老师怎么称呼你" htmlFor="setup-learner-name">
            <Input
              id="setup-learner-name"
              value={shownName}
              maxLength={20}
              readOnly={saving}
              onChange={(e) => {
                setTouched(true);
                setName(e.target.value);
              }}
              placeholder="例如：小明"
              onKeyDown={(e) => e.key === 'Enter' && !e.nativeEvent.isComposing && shownChoice && void save(shownChoice)}
            />
          </SetupField>
          <SetupField label="你是">
            <ToggleGroup
              type="single"
              spacing={3}
              value={shownChoice}
              onValueChange={(v) => {
                if (saving) return;
                // 单选再点已选中的那张会传空值：按选中的身份保存并前进
                const chosen = (v || shownChoice) as Preset | '';
                if (!chosen) return;
                setChoice(chosen);
                void save(chosen);
              }}
              className={cn(choiceGridClass, 'grid-cols-3')}
              aria-label="你是"
              disabled={saving}
            >
              {PRESETS.map((p) => (
                <ToggleGroupItem key={p.value} value={p.value} className={cn(choiceCardClass, 'data-[state=on]:disabled:opacity-100')}>
                  <ChoiceContent icon={p.icon} label={p.label} />
                </ToggleGroupItem>
              ))}
            </ToggleGroup>
          </SetupField>
        </div>
      )}
      {error && <InlineError title={error.title}>{error.message}</InlineError>}
    </SetupFrame>
  );
};
