import React, { useState } from 'react';
import { EmptyState } from '@/components/EmptyState/EmptyState';
import { Brain, Check, ChevronDown, CircleX, Clock, GraduationCap, ListTodo, Loader2, MessagesSquare, Mic, Target, TriangleAlert } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Card } from '@/components/ui/card';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { MetricCard } from '@/components/MetricCard/MetricCard';
import { PageError } from '@/components/PageError';
import { PracticeResultCard } from '@/components/PracticeResultCard';
import { PracticeFrame } from '@/components/PracticeFrame';
import { TodayStepper } from '@/components/TodayStepper';
import { AiTeacherPanel } from '@/components/AiTeacher';
import { useAsyncData } from '@/hooks/useAsyncData';
import { useToday } from '@/hooks/useToday';
import { useToast } from '@/components/Toast/ToastContainer';
import { goTodayStep, todayNextStep, todayStepLabel } from '@/hooks/usePlanPractice';
import { passageService } from '@/services/passageService';
import { practiceService } from '@/services/practiceService';
import { studyService } from '@/services/studyService';
import { wordBookService } from '@/services/wordbookService';
import { planDayChatId } from '@/services/wordExplanationService';
import { formatDate, formatDuration, localDateOf } from '@/utils/datetime';
import { practiceKindLabel } from '@/utils/planMethod';
import { attemptPercent, gradeOf } from '@/utils/practiceGrade';
import { dialogueMaterials, wordsSummary, type DialogueMaterial } from '@/utils/todaySummary';
import { cn } from '@/lib/utils';
import { CheckpointLegend, WordList } from './PracticeResultPage';
import { AttemptReview } from './today-summary/AttemptReview';
import type { PassageAttempt, PassageMode, PassageQuestion } from '@/types/passage';
import type { NavigateFn, PassagePracticeReturn } from '@/navigation';

export interface TodaySummaryPageProps {
  planId?: number;
  /** 哪一天（YYYY-MM-DD，默认今天）：计划日程里回看练完的那天 */
  date?: string;
  returnTo?: PassagePracticeReturn;
  onNavigate?: NavigateFn;
}

/** 今天做完的一套题 */
interface DoneSet {
  key: string;
  label: string;
  mode: PassageMode;
  attempt: PassageAttempt;
  questions: PassageQuestion[];
}

/**
 * 今天的学习总结（D80）：计划里今天的练习连着做完后唯一的结果页，样式同单词拼读的结果页——
 * 总评（等级、单词通过、做题答对、用时）→ 详细统计 → 练习详情：单词逐个的检查点、每套题的错题与解析（可看全部）、朗读；总结卡片上的「AI 老师点评」针对今天的全部练习。
 * 中间每项做完不单独出结果，直接进下一项。
 */
export const TodaySummaryPage: React.FC<TodaySummaryPageProps> = ({ planId, date, returnTo, onNavigate }) => {
  const today = useToday();
  const toast = useToast();
  /** 看的是哪一天 */
  const day = date ?? today;
  const isToday = day === today;
  const [teacherOpen, setTeacherOpen] = useState(false);
  const { data, loading, error, refresh } = useAsyncData(async () => {
    if (!planId) throw new Error('请从学习计划进入');
    const [plan, schedules, tasks, sessions] = await Promise.all([
      studyService.getStudyPlan(planId),
      studyService.getStudyPlanSchedules(planId),
      passageService.getPlanPassages(planId),
      practiceService.getPlanPracticeSessions(planId),
    ]);
    if (!plan.success) throw new Error(plan.error);
    // 单词拼读：今天完成的几次练习（计划可能在最后一项做完时自动完成，所以按练习记录找，不按「今天的日程」找）
    const todaySessions = (sessions.success ? sessions.data : [])
      .filter((s) => s.completed && localDateOf(s.endTime) === day)
      .sort((a, b) => (a.endTime ?? '').localeCompare(b.endTime ?? ''));
    const details = await Promise.all(todaySessions.map((s) => practiceService.getPracticeSessionDetail(s.sessionId)));
    const words = wordsSummary(details.flatMap((d) => (d.success ? d.data.wordStates : [])));
    const wordsTime = todaySessions.reduce((ms, s) => ms + s.activeTime, 0);
    // 做题与朗读：今天完成的任务
    const doneTasks = (tasks.success ? tasks.data : []).filter((t) => t.completedAt && localDateOf(t.completedAt) === day);
    const sets: DoneSet[] = [];
    const reads: string[] = [];
    // 只朗读的任务记下的朗读时长
    const readsTime = doneTasks.filter((t) => !t.attempt || t.setId === null).reduce((ms, t) => ms + (t.readMs ?? 0), 0);
    for (const t of doneTasks) {
      if (!t.attempt || t.setId === null) {
        reads.push(`${practiceKindLabel(t.mode, t.setId)}《${t.title}》`);
        continue;
      }
      const [attempt, set] = await Promise.all([passageService.getAttempt(t.attempt.id), passageService.getQuestionSet(t.setId)]);
      if (attempt.success) {
        sets.push({ key: `p${t.id}`, label: `${practiceKindLabel(t.mode, t.setId)}《${t.title}》`, mode: t.mode, attempt: attempt.data, questions: set.success ? set.data.questions : [] });
      }
    }
    const nextDates = [
      ...(schedules.success ? schedules.data.filter((s) => !s.completed && s.schedule_date > today).map((s) => s.schedule_date) : []),
      ...(tasks.success ? tasks.data.filter((t) => !t.completedAt && t.scheduledDate > today).map((t) => t.scheduledDate) : []),
    ].sort();
    // 今天还没做的（从计划卡或日程里提前打开总结时）：标题不说「都完成了」，给个接着做的入口
    const next = day === today ? await todayNextStep(planId, plan.data.practice_content) : { step: null, remaining: 0 };
    // 对话练习（D92）：用今天学过的素材接着说；今天练了单词时带上计划里的词汇本（「素材里的词」这类内部词表不在正式列表里）
    let books: { id: number; title: string }[] = [];
    if (details.length > 0) {
      const [ids, all] = await Promise.all([studyService.getStudyPlanWordBooks(planId), wordBookService.getAllWordBooks(false, 'normal')]);
      if (ids.success && all.success) books = all.data.filter((b) => ids.data.includes(b.id)).map((b) => ({ id: b.id, title: b.title }));
    }
    const dialogues = dialogueMaterials(doneTasks, books);
    return { plan: plan.data, words, wordsTime, readsTime, sets, reads, nextDate: nextDates[0] ?? null, next, dialogues };
  });

  const openDialogue = (m: DialogueMaterial) =>
    onNavigate?.('dialogue-practice', { kind: m.kind, refId: m.refId, summary: { planId: planId!, date, returnTo } });

  const back = () => {
    if (returnTo === 'home') onNavigate?.('home');
    else if (returnTo === 'calendar') onNavigate?.('calendar');
    else if (planId) onNavigate?.('plan-detail', { planId });
    else onNavigate?.('plans');
  };
  const container = 'mx-auto flex w-full max-w-[1400px] flex-col gap-6 px-8 py-7';
  const frame = (content: React.ReactNode) => (
    <PracticeFrame onExit={back} center={<TodayStepper planId={isToday ? planId : undefined} current={null} fallback={isToday ? '今天的学习' : `${formatDate(day)}的学习`} />}>
      {content}
    </PracticeFrame>
  );

  if (error) {
    return frame(
      <div className={container}>
        <PageError title="无法打开今天的学习总结" message={error.message} onRetry={refresh} back={{ label: '返回计划', onClick: back }} />
      </div>
    );
  }
  if (loading || !data) {
    return frame(
      <div className={cn(container, 'items-center py-20 text-muted-foreground')} role="status">
        <Loader2 className="size-5 animate-spin" />
      </div>
    );
  }

  const { words, sets, reads } = data;
  const hasWords = words.total > 0;
  const objectiveTotal = sets.reduce((n, s) => n + s.attempt.objectiveTotal, 0);
  const objectiveCorrect = sets.reduce((n, s) => n + s.attempt.objectiveCorrect, 0);
  const setsTime = sets.reduce((n, s) => n + s.attempt.activeTime, 0);
  const wrongQuestions = objectiveTotal - objectiveCorrect;
  // 总评：单词通过率与每套题的正确率平均
  const parts = [...(hasWords ? [(words.passed / words.total) * 100] : []), ...sets.map((s) => attemptPercent(s.attempt))];
  const overall = parts.length > 0 ? parts.reduce((a, b) => a + b, 0) / parts.length : 100;
  const itemCount = (hasWords ? 1 : 0) + sets.length + reads.length;

  return frame(
    <div className={container}>
      <PracticeResultCard
        grade={gradeOf(overall)}
        title={!isToday ? `${formatDate(day)}的练习` : data.next.step ? `今天还有 ${data.next.remaining} 项没做` : '今天的练习都完成了'}
        notes={[
          `${data.plan.name} · 完成 ${itemCount} 项`,
          words.skipped > 0 ? `其中 ${words.skipped} 个词点了「我已掌握」跳过` : null,
        ]}
        metrics={[
          ...(hasWords ? [{ label: '单词通过', value: `${words.passed} / ${words.total}`, title: '每一步第一次就写对，小测也没写错' }] : []),
          ...(objectiveTotal > 0 ? [{ label: '做题答对', value: `${objectiveCorrect} / ${objectiveTotal}` }] : []),
          { label: '练习时间', value: formatDuration(data.wordsTime + setsTime + data.readsTime) },
        ]}
        footer={
          <div className="flex items-center gap-4">
            <p className="min-w-0 flex-1 text-right text-sm text-muted-foreground">{data.next.step ? '' : data.nextDate ? `下次学习：${formatDate(data.nextDate)}` : '计划里的内容都学完了'}</p>
            {/* AI 老师点评今天的全部练习：单词逐个的情况、每套题的逐题作答都在它的上下文里 */}
            <Button size="lg" variant="outline" onClick={() => setTeacherOpen(true)}>
              <GraduationCap />
              AI 老师点评
            </Button>
            {data.dialogues.length === 1 && (
              <Button size="lg" variant="outline" onClick={() => openDialogue(data.dialogues[0])}>
                <MessagesSquare />
                对话练习
              </Button>
            )}
            {data.dialogues.length > 1 && (
              <DropdownMenu>
                <DropdownMenuTrigger asChild>
                  <Button size="lg" variant="outline">
                    <MessagesSquare />
                    对话练习
                    <ChevronDown />
                  </Button>
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end">
                  {data.dialogues.map((m) => (
                    <DropdownMenuItem key={`${m.kind}-${m.refId}`} onSelect={() => openDialogue(m)}>
                      {m.label}
                    </DropdownMenuItem>
                  ))}
                </DropdownMenuContent>
              </DropdownMenu>
            )}
            {data.next.step && planId ? (
              <Button size="lg" onClick={() => data.next.step && goTodayStep(data.next.step, planId, onNavigate, returnTo ?? 'plan-detail')}>
                继续：{todayStepLabel(data.next.step)}
              </Button>
            ) : (
              <Button size="lg" onClick={back}>
                {returnTo === 'home' ? '返回首页' : returnTo === 'calendar' ? '返回日历' : '返回计划'}
              </Button>
            )}
          </div>
        }
      />

      <section className="space-y-3">
        <h2 className="text-base font-semibold">详细统计</h2>
        <div className="grid grid-cols-4 gap-3">
          {hasWords && <MetricCard label="一次答对率" value={words.stepAccuracy.toFixed(1)} unit="%" icon={Target} tip="单词拼读每一步第一次作答就写对的比例" />}
          {hasWords && <MetricCard label="需要复习" value={words.difficultList.length} unit="个词" icon={TriangleAlert} />}
          {objectiveTotal > 0 && <MetricCard label="做错" value={wrongQuestions} unit="题" icon={CircleX} />}
          <MetricCard label="练习时间" value={formatDuration(data.wordsTime + setsTime + data.readsTime)} icon={Clock} />
        </div>
      </section>

      <section className="flex flex-col gap-5">
        <h2 className="text-base font-semibold">练习详情</h2>
        {hasWords && (
          <div className="flex flex-col gap-4">
            <div className="flex items-center justify-between">
              <h3 className="flex items-center gap-2 font-medium">
                <Brain className="size-4 text-muted-foreground" />
                单词拼读
                <span className="text-sm font-normal text-muted-foreground tabular-nums">
                  通过 {words.passed} / {words.total} · {formatDuration(data.wordsTime)}
                </span>
              </h3>
              <CheckpointLegend />
            </div>
            <WordList title="需要复习" icon={<TriangleAlert className="size-4 text-warning" />} words={words.difficultList} say={null} showScore={false} />
            <WordList title="通过" icon={<Check className="size-4 text-success" />} words={words.passedList} say={null} showScore={false} />
          </div>
        )}
        {sets.map((s) => (
          <AttemptReview key={s.key} label={s.label} mode={s.mode} attempt={s.attempt} questions={s.questions}
            onRegrade={async () => {
              const r = await passageService.regradeOpen(s.attempt.id);
              if (!r.success) toast.showError('无法重新评分', r.error);
              else void refresh();
            }}
          />
        ))}
        {reads.length > 0 && (
          <Card className="gap-0 divide-y p-0">
            {reads.map((r) => (
              <div key={r} className="flex items-center gap-3 px-5 py-3.5">
                <Mic className="size-5 shrink-0 text-muted-foreground" />
                <span className="min-w-0 flex-1 truncate font-medium">{r}</span>
                <span className="text-sm text-muted-foreground">读完了</span>
              </div>
            ))}
          </Card>
        )}
        {itemCount === 0 && <EmptyState icon={<ListTodo />} title={isToday ? '今天还没有做完的练习' : '这一天没有做完的练习'} />}
      </section>

      {teacherOpen && planId && <AiTeacherPanel word={isToday ? '今天的练习' : `${formatDate(day)}的练习`} wordId={planDayChatId(planId, day)} review onClose={() => setTeacherOpen(false)} />}
    </div>
  );
};
