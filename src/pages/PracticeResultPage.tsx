import React, { useEffect, useState } from 'react';
import { Check, Clock, GraduationCap, Mic, Minus, PauseCircle, RotateCw, Target, TriangleAlert, X } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { AiTeacherPanel } from '@/components/AiTeacher';
import { sessionChatId } from '@/services/wordExplanationService';
import { Badge } from '@/components/ui/badge';
import { Card } from '@/components/ui/card';
import { MetricCard } from '@/components/MetricCard/MetricCard';
import { cn } from '@/lib/utils';
import { formatDuration, nowInstant } from '@/utils/datetime';
import { checkpointTitle, wordCheckpoints, type CheckpointStatus } from '@/utils/practiceCheckpoints';
import type { PracticeResult, WordPracticeState } from '@/types/study';
import type { NavigateFn, PassagePracticeReturn } from '@/navigation';
import { TodayNext, useTodayNextStep } from '@/components/TodayNext';
import { PracticeResultCard, resultTitle } from '@/components/PracticeResultCard';
import { gradeOf } from '@/utils/practiceGrade';
import { PracticeFrame } from '@/components/PracticeFrame';
import { TodayStepper } from '@/components/TodayStepper';
import { BAND_LABEL, BAND_STYLE, practiceOverall, practicePronunciation, strictnessFor, type PracticePronunciation, type Strictness } from '@/utils/pronunciation';
import { pronunciationService } from '@/services/pronunciationService';
import { promptProfileService } from '@/services/promptProfileService';

export interface PracticeResultPageProps {
  /** 练习结果数据（returnTo：做完今天的练习后回到哪里） */
  result?: PracticeResult & { returnTo?: PassagePracticeReturn; planName?: string };
  /** Navigation handler */
  onNavigate?: NavigateFn;
}

const EMPTY_RESULT: PracticeResult = {
  sessionId: 'unknown',
  planId: 0,
  scheduleId: 0,
  scheduleDate: '',
  totalWords: 0,
  passedWords: 0,
  totalSteps: 0,
  correctSteps: 0,
  stepAccuracy: 0,
  wordAccuracy: 0,
  totalTime: 0,
  activeTime: 0,
  pauseCount: 0,
  averageTimePerWord: 0,
  difficultWords: [],
  passedWordsList: [],
  completedAt: nowInstant(),
};

const STATUS_META: Record<CheckpointStatus, { icon: React.ComponentType<{ className?: string }>; className: string }> = {
  first: { icon: Check, className: 'bg-success-soft text-success' },
  fixed: { icon: RotateCw, className: 'bg-warning-soft text-warning' },
  missed: { icon: X, className: 'bg-destructive/10 text-destructive' },
  none: { icon: Minus, className: 'bg-muted text-muted-foreground' },
};


/** 检查点图例：一次就对 / 查后改对 / 没写对（练习结果与今天的学习总结共用） */
export const CheckpointLegend: React.FC = () => (
  <div className="flex gap-3 text-xs text-muted-foreground" aria-label="图例">
    {(
      [
        ['first', '一次就对'],
        ['fixed', '查后改对'],
        ['missed', '没写对'],
      ] as const
    ).map(([status, label]) => {
      const Icon = STATUS_META[status].icon;
      return (
        <span key={status} className="inline-flex items-center gap-1">
          <span className={cn('flex size-4 items-center justify-center rounded-full', STATUS_META[status].className)}>
            <Icon className="size-2.5" />
          </span>
          {label}
        </span>
      );
    })}
  </div>
);

/** 每个词的检查点：刚学写 / 隔词写 / 听写 / 小测；复习词只有一个“复习”；跟读过的再加一个「说」 */
const CheckpointBadges: React.FC<{ wordState: WordPracticeState; say?: PracticePronunciation | null; showScore: boolean }> = ({ wordState, say, showScore }) => {
  const read = say?.bands.get(wordState.wordId);
  return (
  <div className="flex flex-wrap gap-1">
    {wordCheckpoints(wordState).map((c) => {
      const meta = STATUS_META[c.status];
      return (
        <span key={c.key} title={checkpointTitle(c)} className={cn('inline-flex h-5 items-center gap-1 rounded-full px-1.5 text-[11px]', meta.className)}>
          <meta.icon className="size-3" />
          {c.label}
        </span>
      );
    })}
    {read && (
      <span title={`跟读：${BAND_LABEL[read.band]} · ${read.score}`} className={cn('inline-flex h-5 items-center gap-1 rounded-full px-1.5 text-[11px]', BAND_STYLE[read.band])}>
        <Mic className="size-3" />
        说{showScore ? ` ${read.score}` : ''}
      </span>
    )}
  </div>
  );
};

export const WordList: React.FC<{ title: string; icon: React.ReactNode; words: WordPracticeState[]; say: PracticePronunciation | null; showScore: boolean }> = ({ title, icon, words, say, showScore }) => {
  const valid = words.filter((w) => w?.wordInfo?.word);
  if (valid.length === 0) return null;
  return (
    <section className="space-y-3">
      <h3 className="flex items-center gap-2 text-sm font-semibold">
        {icon}
        {title}（{valid.length} 个）
      </h3>
      <div className="grid grid-cols-4 gap-3">
        {valid.map((w) => (
          <Card key={w.wordId} className="gap-2 p-3">
            <div className="flex items-baseline justify-between gap-2">
              <span className="truncate font-semibold select-text">{w.wordInfo.word}</span>
              <span className="flex shrink-0 gap-1">
                {w.known && <Badge variant="outline">跳过</Badge>}
                {w.isReview && <Badge variant="secondary">复习</Badge>}
              </span>
            </div>
            <div className="text-sm select-text">{w.wordInfo.meaning || '暂无释义'}</div>
            {w.wordInfo.ipa && <div className="text-xs text-muted-foreground select-text">{w.wordInfo.ipa}</div>}
            <CheckpointBadges wordState={w} say={say} showScore={showScore} />
          </Card>
        ))}
      </div>
    </section>
  );
};

/**
 * 练习结果（shadcn，外壳由 AppShell 提供）：等级与关键数据、详细统计、每个词的检查点、继续学习 / 返回首页。
 * 数据来自路由参数（练习完成时后端返回）。功能清单见 feature-inventory.md §10。
 */
export const PracticeResultPage: React.FC<PracticeResultPageProps> = ({ result, onNavigate }) => {
  const r = result ?? EMPTY_RESULT;
  const returnTo = result?.returnTo;
  // 跟读的档位按学习者与设置的严格程度（与练习时一致）
  const [learner, setLearner] = useState<string | undefined>(undefined);
  const [strictness, setStrictness] = useState<Strictness | 'auto'>('auto');
  useEffect(() => {
    if (!r.pronunciation?.length) return;
    void promptProfileService.getProfile().then((p) => p.success && setLearner(p.data.learner));
    void pronunciationService.status().then((p) => p.success && setStrictness(p.data.settings.strictness));
  }, [r.pronunciation]);
  const say = practicePronunciation(r.pronunciation, strictnessFor(learner, strictness));
  const showScore = learner !== undefined && learner !== 'primary';
  // 总评：拼写为主，跟读也算一部分（不影响通过与复习安排）
  const g = gradeOf(practiceOverall(r.wordAccuracy, say));
  // 一天的练习连着做（D74）：今天还有别的练习时，标题说清只是单词拼读做完了，下一项放在卡片右边最显眼的位置
  const next = useTodayNextStep(r.planId || undefined);

  /** AI 老师点评这次练习（有真实的练习记录时） */
  const [teacherOpen, setTeacherOpen] = useState(false);
  const canReview = r.sessionId !== EMPTY_RESULT.sessionId && r.totalWords > 0;

  const exit = () => (returnTo === 'home' ? onNavigate?.('home') : returnTo === 'calendar' ? onNavigate?.('calendar') : r.planId ? onNavigate?.('plan-detail', { planId: r.planId }) : onNavigate?.('plans'));
  return (
    <PracticeFrame onExit={exit} exitLabel="离开" center={<TodayStepper planId={r.planId || undefined} current={{ kind: 'words' }} currentDone fallback="单词拼读" />}>
    <div className="mx-auto flex w-full max-w-[1400px] flex-col gap-6 px-8 py-7">
      <PracticeResultCard
        grade={g}
        title={resultTitle('单词拼读', next)}
        notes={[
          (r.knownWords ?? 0) > 0 ? `其中 ${r.knownWords} 个词点了「我已掌握」跳过` : null,
          r.extra ? '这天之前已经练完，这次是加练，不改变记忆进度' : null,
        ]}
        metrics={[
          { label: '本次通过', value: `${r.passedWords} / ${r.totalWords}`, title: '每一步第一次就写对，小测也没写错' },
          { label: '通过率', value: `${r.wordAccuracy.toFixed(1)}%` },
          ...(say ? [{ label: '跟读过关', value: `${say.passed} / ${say.read}`, title: '读得很好或还差一点' }] : []),
          { label: '练习时间', value: formatDuration(r.activeTime) },
        ]}
        tools={
          canReview ? (
            <Button variant="outline" size="sm" onClick={() => setTeacherOpen(true)}>
              <GraduationCap />
              AI 老师点评
            </Button>
          ) : undefined
        }
        footer={
          r.planId ? (
            <TodayNext planId={r.planId} next={next} footer returnTo={returnTo ?? 'plan-detail'} onNavigate={onNavigate} doneLabel="查看今天的学习总结" onDone={() => onNavigate?.('today-summary', { planId: r.planId, returnTo, planName: result?.planName })} />
          ) : undefined
        }
      />

      <section className="space-y-3">
        <h2 className="text-base font-semibold">详细统计</h2>
        <div className={cn('grid gap-3', say ? 'grid-cols-5' : 'grid-cols-4')}>
          <MetricCard label="一次答对率" value={r.stepAccuracy.toFixed(1)} unit="%" icon={Target} tip="每一步第一次作答就写对的比例" />
          <MetricCard label="平均用时" value={Math.round(r.averageTimePerWord / 1000)} unit="秒/词" icon={Clock} />
          <MetricCard label="暂停次数" value={r.pauseCount} unit="次" icon={PauseCircle} />
          <MetricCard label="需要复习" value={r.difficultWords.length} unit="个" icon={TriangleAlert} />
          {say && <MetricCard label="跟读平均分" value={say.average} unit="分" icon={Mic} />}
        </div>
      </section>

      <section className="flex flex-col gap-5">
        <div className="flex items-center justify-between">
          <h2 className="text-base font-semibold">练习详情</h2>
          <CheckpointLegend />
        </div>
        <WordList title="本次通过" icon={<Check className="size-4 text-success" />} words={r.passedWordsList ?? []} say={say} showScore={showScore} />
        <WordList title="需要复习" icon={<TriangleAlert className="size-4 text-warning" />} words={r.difficultWords ?? []} say={say} showScore={showScore} />
      </section>

    </div>
    {teacherOpen && canReview && <AiTeacherPanel word="这次单词拼读" wordId={sessionChatId(r.sessionId)} review onClose={() => setTeacherOpen(false)} />}
    </PracticeFrame>
  );
};
