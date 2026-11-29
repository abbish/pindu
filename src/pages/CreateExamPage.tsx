import React, { useEffect, useMemo, useState } from 'react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import { open as openFileDialog } from '@tauri-apps/plugin-dialog';
import { ArrowLeft, BookOpen, FileText, FileUp, Loader2, Sparkles, Wand2, X } from 'lucide-react';
import {
  AlertDialog,
  AlertDialogAction,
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
import { Checkbox } from '@/components/ui/checkbox';
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { Textarea } from '@/components/ui/textarea';
import { InlineError } from '@/components/InlineError';
import { PageHeader } from '@/components/PageHeader/PageHeader';
import { usePageTitle } from '@/components/AppShell/pageTitle';
import { JobPanel, jobErrorText } from '@/components/Jobs';
import { useJob } from '@/hooks/useJobs';
import { useToast } from '@/components/Toast/ToastContainer';
import { cn } from '@/lib/utils';
import { examService } from '@/services/examService';
import { passageService } from '@/services/passageService';
import { videoService } from '@/services/videoService';
import { wordBookService } from '@/services/wordbookService';
import { examFacts } from '@/utils/exam';
import { dropUnpairedBold } from '@/utils/markdownText';
import { PROTOTYPE_LABEL, SKILL_LABEL, type DirectionMaterial, type ExamDetail, type ExamSummary, type Skill } from '@/types/exam';
import type { CreateExamMode, NavigateFn } from '@/navigation';
import { TranscribeExamForm } from './create-exam/TranscribeExamForm';

export interface CreateExamPageProps {
  copyFromExamId?: number;
  /** 重新规划这份试卷（出卷方向 → AI 规划 → 出题，和新建同一个流程） */
  replanExamId?: number;
  /** 直接进某一种方式（不显示选择） */
  mode?: CreateExamMode;
  onNavigate: NavigateFn;
}


const SKILLS: Skill[] = ['reading', 'listening', 'writing', 'speaking', 'language'];

/** 参照的考试只是常用的说法，点了填进输入框；考试长什么样由 AI 按它的了解来定 */
const STYLE_SUGGESTIONS = ['雅思学术类', '托福', '大学英语四级', '大学英语六级', '高考英语', '中考英语', '剑桥 PET'];

const SAMPLE_EXTENSIONS = ['pdf', 'png', 'jpg', 'jpeg', 'webp', 'gif', 'docx'];

/** 一份可选的素材（短文 / 场景片段 / 词汇本） */
interface MaterialOption extends DirectionMaterial {
  title: string;
  /** 短文 / 场景片段 / 词汇本 */
  group: string;
}

const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;

/** 选素材的大弹窗：短文、场景片段、词汇本，勾选后带进出卷方向 */
const MaterialPicker: React.FC<{ open: boolean; value: DirectionMaterial[]; onClose: () => void; onChange: (v: DirectionMaterial[]) => void }> = ({ open, value, onClose, onChange }) => {
  const [options, setOptions] = useState<MaterialOption[] | null>(null);
  const [picked, setPicked] = useState<DirectionMaterial[]>(value);
  const [query, setQuery] = useState('');

  useEffect(() => {
    if (!open) return;
    setPicked(value);
    if (options) return;
    void (async () => {
      const [passages, clips, books] = await Promise.all([passageService.getPassages(), videoService.getClips(), wordBookService.getAllWordBooks(false, 'normal')]);
      const out: MaterialOption[] = [];
      if (passages.success) out.push(...passages.data.map((p) => ({ kind: 'passage' as const, id: p.id, title: p.title, group: '短文' })));
      if (clips.success) out.push(...clips.data.map((c) => ({ kind: 'passage' as const, id: c.id, title: c.title, group: '场景片段' })));
      if (books.success) out.push(...books.data.map((b) => ({ kind: 'word_book' as const, id: b.id, title: b.title, group: '词汇本' })));
      setOptions(out);
    })();
  }, [open, value, options]);

  const q = query.trim().toLowerCase();
  const shown = (options ?? []).filter((o) => !q || o.title.toLowerCase().includes(q));
  const isPicked = (o: DirectionMaterial) => picked.some((p) => p.kind === o.kind && p.id === o.id);
  const toggle = (o: MaterialOption) =>
    setPicked((list) => (isPicked(o) ? list.filter((p) => !(p.kind === o.kind && p.id === o.id)) : [...list, { kind: o.kind, id: o.id }]));

  return (
    <Dialog open={open} onOpenChange={(v) => !v && onClose()}>
      <DialogContent className="flex max-h-[85vh] flex-col sm:max-w-4xl" aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>选择要用的素材</DialogTitle>
        </DialogHeader>
        <Input value={query} onChange={(e) => setQuery(e.target.value)} placeholder="搜索素材名称" aria-label="搜索素材名称" />
        <div className="min-h-0 flex-1 overflow-y-auto">
          {options === null ? (
            <div className="flex items-center gap-2 py-6 text-sm text-muted-foreground">
              <Loader2 className="size-4 animate-spin" />
              正在读取素材
            </div>
          ) : shown.length === 0 ? (
            <div className="py-6 text-sm text-muted-foreground">没有可选的素材</div>
          ) : (
            ['短文', '场景片段', '词汇本'].map((group) => {
              const items = shown.filter((o) => o.group === group);
              if (items.length === 0) return null;
              return (
                <section key={group} className="mb-4">
                  <div className="mb-2 text-xs font-medium text-muted-foreground">{group}</div>
                  <div className="grid grid-cols-2 gap-2">
                    {items.map((o) => (
                      <label key={`${o.kind}-${o.id}`} className={cn('flex cursor-pointer items-center gap-2 rounded-lg border px-3 py-2 text-sm', isPicked(o) && 'border-primary')}>
                        <Checkbox checked={isPicked(o)} onCheckedChange={() => toggle(o)} />
                        <span className="truncate">{o.title}</span>
                      </label>
                    ))}
                  </div>
                </section>
              );
            })
          )}
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            取消
          </Button>
          <Button
            onClick={() => {
              onChange(picked);
              onClose();
            }}
          >
            用这 {picked.length} 份素材
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
};

/** 规划结果：AI 对这场考试的理解 + 结构概览 */
const PlanReview: React.FC<{ exam: ExamDetail }> = ({ exam }) => (
  <div className="flex flex-col gap-4">
    {exam.understanding && (
      <Card className="gap-2 px-5 py-4">
        <div className="text-sm font-semibold">AI 对这场考试的理解</div>
        <div className="markdown-body text-sm select-text">
          <ReactMarkdown remarkPlugins={[remarkGfm]}>{dropUnpairedBold(exam.understanding)}</ReactMarkdown>
        </div>
      </Card>
    )}
    <Card className="gap-3 px-5 py-4">
      <div className="flex items-baseline justify-between gap-2">
        <div className="text-sm font-semibold">试卷结构</div>
        <div className="text-xs text-muted-foreground">{examFacts(exam)}</div>
      </div>
      {exam.sections.map((s) => (
        <div key={s.id} className="rounded-lg border px-4 py-3">
          <div className="flex items-center gap-2 text-sm font-medium">
            <Badge variant="outline" className="font-normal">
              {SKILL_LABEL[s.skill]}
            </Badge>
            {s.title}
          </div>
          <ul className="mt-2 flex flex-col gap-1 text-sm">
            {s.groups.map((g) => (
              <li key={g.id ?? g.typeName} className="flex items-center gap-2">
                <span className="min-w-0 flex-1 truncate">{g.typeName}</span>
                <span className="shrink-0 text-xs text-muted-foreground">
                  {PROTOTYPE_LABEL[g.params.prototype]} · {g.count} 题 × {g.points} 分
                  {g.material.source === 'new_passage' ? ' · 要写新文章' : g.material.source === 'passage' ? ' · 用已有短文' : ''}
                </span>
              </li>
            ))}
          </ul>
        </div>
      ))}
    </Card>
  </div>
);

/**
 * 新建试卷（页面，D83：审阅、调整 AI 规划本身就是主要工作）。试卷库「新建试卷」菜单里两种：
 * - AI 出卷：① 出卷方向（参照的考试、技能、难度、主题、要求、素材、样卷；或照已有试卷的结构）
 *   ② AI 规划：先读样卷（有的话），再写出它对这场考试的理解与结构；可以写修改意见重新规划
 *   ③ 出题（后台任务），到试卷详情里看进度。离开页面后试卷作为草稿留在试卷库里，任务照常进行。
 * - 照原卷录入（D91）：见 `create-exam/TranscribeExamForm`。
 */
export const CreateExamPage: React.FC<CreateExamPageProps> = ({ copyFromExamId, replanExamId, mode, onNavigate }) => {
  const transcribe = mode === 'transcribe' && !copyFromExamId && !replanExamId;
  usePageTitle(transcribe ? '照原卷录入' : replanExamId ? '重新规划' : null);
  const header = (
    <PageHeader
      title={transcribe ? '照原卷录入' : replanExamId ? '重新规划' : '新建试卷'}
      actions={
        <Button variant="ghost" onClick={() => (replanExamId ? onNavigate('exam-detail', { examId: replanExamId }) : onNavigate('exams'))}>
          <ArrowLeft />
          {replanExamId ? '返回试卷' : '试卷库'}
        </Button>
      }
    />
  );
  if (transcribe) {
    return (
      <div className="mx-auto flex w-full max-w-[1000px] flex-col gap-6 px-8 py-7">
        {header}
        <TranscribeExamForm onNavigate={onNavigate} />
      </div>
    );
  }
  return <GenerateExam copyFromExamId={replanExamId ? undefined : copyFromExamId} replanExamId={replanExamId} header={header} onNavigate={onNavigate} />;
};

/**
 * AI 出一份新卷：出卷方向 → AI 规划 → 出题。重新规划（replanExamId）走同一个流程：打开时先看 AI 现在的理解，
 * 写修改意见重新规划，或「改出卷方向」回到表单；结构会整体换掉，已经有题时先确认。
 */
const GenerateExam: React.FC<{ copyFromExamId?: number; replanExamId?: number; header: React.ReactNode; onNavigate: NavigateFn }> = ({ copyFromExamId, replanExamId, header, onNavigate }) => {
  const toast = useToast();
  const [title, setTitle] = useState('');
  const [style, setStyle] = useState('');
  const [skills, setSkills] = useState<Skill[]>(['reading', 'listening', 'writing']);
  const [difficulty, setDifficulty] = useState('');
  const [topic, setTopic] = useState('');
  const [requirements, setRequirements] = useState('');
  const [materials, setMaterials] = useState<DirectionMaterial[]>([]);
  const [files, setFiles] = useState<string[]>([]);
  const [copyFrom, setCopyFrom] = useState<string>(copyFromExamId ? String(copyFromExamId) : 'none');
  const [exams, setExams] = useState<ExamSummary[]>([]);
  const [picking, setPicking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  /** 已建好的草稿 */
  const [exam, setExam] = useState<ExamDetail | null>(null);
  const [jobId, setJobId] = useState<string | null>(null);
  /** 当前任务做的是哪一步：先读样卷再规划 */
  const [phase, setPhase] = useState<'analyze' | 'plan' | null>(null);
  const job = useJob(jobId);
  const [feedback, setFeedback] = useState('');
  const replan = replanExamId != null;
  /** 重新规划：在改出卷方向（表单）还是看规划结果 */
  const [editingDirection, setEditingDirection] = useState(false);
  /** 重新规划：这次规划过了（之后才出题） */
  const [replanned, setReplanned] = useState(false);
  /** 等确认的重新规划（结构会换掉、已出的题清掉） */
  const [confirmRun, setConfirmRun] = useState<(() => Promise<void>) | null>(null);

  useEffect(() => {
    if (replan) return;
    void examService.getExams().then((r) => r.success && setExams(r.data.filter((e) => e.sectionCount > 0)));
  }, [replan]);

  // 重新规划：读这份试卷，方向填进表单；还没规划过的直接看表单。考过的不能重新规划（以前的成绩会对不上）
  const [locked, setLocked] = useState(false);
  useEffect(() => {
    if (replanExamId == null) return;
    void examService.getAttempts(replanExamId).then((r) => {
      if (r.success && r.data.some((a) => a.status !== 'in_progress')) {
        setLocked(true);
        setError('这份试卷已经考过，不能重新规划。可以用「照这份的结构新建…」另出一份');
      }
    });
    void examService.getExam(replanExamId).then((r) => {
      if (!r.success) return setError(r.error);
      const d = r.data.direction;
      setExam(r.data);
      setStyle(d.examStyle ?? '');
      setSkills(d.skills);
      setDifficulty(d.difficulty ?? '');
      setTopic(d.topic ?? '');
      setRequirements(d.requirements ?? '');
      setMaterials(d.materials);
      setEditingDirection(!r.data.understanding || r.data.sections.length === 0);
    });
  }, [replanExamId]);

  const itemCount = exam ? exam.sections.reduce((sum, s) => sum + s.groups.reduce((n, g) => n + g.items.length, 0), 0) : 0;
  /** 重新规划会换掉结构：已经有题时先确认 */
  const withConfirm = (run: () => Promise<void>) => (replan && itemCount > 0 ? setConfirmRun(() => run) : void run());

  // 照已有试卷的结构：方向跟着那份
  useEffect(() => {
    if (copyFrom === 'none') return;
    void examService.getExam(Number(copyFrom)).then((r) => {
      if (!r.success) return;
      const d = r.data.direction;
      setStyle(d.examStyle ?? '');
      setSkills(d.skills);
      setDifficulty(d.difficulty ?? '');
      setTopic('');
      setRequirements(d.requirements ?? '');
    });
  }, [copyFrom]);

  const reload = async (id: number) => {
    const r = await examService.getExam(id);
    if (r.success) setExam(r.data);
  };

  const plan = async (examId: number, withFeedback?: string) => {
    const r = await examService.startPlanning({ examId, feedback: withFeedback ?? null });
    if (!r.success) {
      // 读完样卷接着规划时被拒（如试卷已经考过）：收起任务面板，让错误看得见
      setJobId(null);
      setPhase(null);
      setError(r.error);
      return;
    }
    // 上一次的错误（规划失败、被拒）不再挂着
    setError(null);
    setPhase('plan');
    setJobId(r.data);
  };

  // 任务结束：读完样卷接着规划；规划完显示结果
  useEffect(() => {
    if (!job || !exam || job.status === 'queued' || job.status === 'running') return;
    if (job.status === 'succeeded') {
      if (phase === 'analyze') {
        void plan(exam.id);
      } else {
        setJobId(null);
        setPhase(null);
        setFeedback('');
        setError(null);
        // 规划成功了才能按新结构出题
        setReplanned(true);
        void reload(exam.id);
      }
    } else {
      setError(job.status === 'failed' ? jobErrorText(job) : null);
      setJobId(null);
      setPhase(null);
    }
  }, [job?.status]);

  const toggleSkill = (s: Skill) => setSkills((list) => (list.includes(s) ? list.filter((x) => x !== s) : [...list, s]));

  const pickFiles = async () => {
    const picked = await openFileDialog({ multiple: true, filters: [{ name: '试卷（PDF、图片、Word）', extensions: SAMPLE_EXTENSIONS }] });
    if (!picked) return;
    const list = Array.isArray(picked) ? picked : [picked];
    setFiles((old) => [...old, ...list.filter((f) => !old.includes(f))]);
  };

  const direction = useMemo(
    () => ({
      examStyle: style.trim() || null,
      skills,
      difficulty: difficulty.trim() || null,
      topic: topic.trim() || null,
      requirements: requirements.trim() || null,
      sample: null,
      materials,
    }),
    [style, skills, difficulty, topic, requirements, materials]
  );

  /** 重新规划：保存改过的方向 →（读样卷 →）AI 规划 */
  const startReplan = async () => {
    if (!exam) return;
    setSubmitting(true);
    const saved = await examService.updateDirection({ examId: exam.id, direction: { ...exam.direction, ...direction, sample: exam.direction.sample } });
    setSubmitting(false);
    if (!saved.success) return setError(saved.error);
    setExam(saved.data);
    setEditingDirection(false);
    if (files.length > 0) {
      const r = await examService.startAnalysis({ examId: exam.id, files });
      if (!r.success) return setError(r.error);
      setFiles([]);
      setPhase('analyze');
      setJobId(r.data);
    } else {
      await plan(exam.id);
    }
  };

  /** 建草稿 → （读样卷 →）AI 规划；照已有结构时直接看结构 */
  const start = async () => {
    if (skills.length === 0) {
      setError('至少选一项要考的技能');
      return;
    }
    setError(null);
    if (replan) return withConfirm(startReplan);
    setSubmitting(true);
    const created = await examService.createExam({
      title: title.trim() || null,
      direction,
      copyFromExamId: copyFrom === 'none' ? null : Number(copyFrom),
    });
    setSubmitting(false);
    if (!created.success) {
      setError(created.error);
      return;
    }
    setExam(created.data);
    if (copyFrom !== 'none') return;
    if (files.length > 0) {
      const r = await examService.startAnalysis({ examId: created.data.id, files });
      if (!r.success) {
        setError(r.error);
        return;
      }
      setPhase('analyze');
      setJobId(r.data);
    } else {
      await plan(created.data.id);
    }
  };

  const generate = async () => {
    if (!exam) return;
    const r = await examService.startGeneration({ examId: exam.id });
    if (!r.success) {
      toast.showError('无法开始出题', r.error);
      return;
    }
    onNavigate('exam-detail', { examId: exam.id });
  };

  const busy = Boolean(jobId);
  const planned = exam && exam.sections.length > 0;

  return (
    <div className="mx-auto flex w-full max-w-[1000px] flex-col gap-6 px-8 py-7">
      {header}

      {(!exam || (editingDirection && !busy)) && (
        <Card className="gap-5 px-6 py-5">
          <div className="grid gap-2">
            <Label htmlFor="exam-style">参照的考试</Label>
            <Input id="exam-style" value={style} onChange={(e) => setStyle(e.target.value)} placeholder="例如：雅思学术类、江苏中考英语；也可以不填，按下面的要求出" maxLength={60} />
            <div className="flex flex-wrap gap-1">
              {STYLE_SUGGESTIONS.map((s) => (
                <Button key={s} type="button" size="sm" variant={style === s ? 'secondary' : 'ghost'} className="h-7" onClick={() => setStyle(s)}>
                  {s}
                </Button>
              ))}
            </div>
          </div>

          <div className="grid gap-2">
            <Label>要考的技能</Label>
            <div className="flex flex-wrap gap-2">
              {SKILLS.map((s) => (
                <Button key={s} type="button" size="sm" variant={skills.includes(s) ? 'default' : 'outline'} aria-pressed={skills.includes(s)} onClick={() => toggleSkill(s)}>
                  {SKILL_LABEL[s]}
                </Button>
              ))}
            </div>
            {skills.includes('speaking') && <p className="text-xs text-muted-foreground">口语题要先在「设置 → 本机模型」里下载语音输入模型，朗读题还要发音评估模型。</p>}
          </div>

          <div className="grid grid-cols-2 gap-4 max-md:grid-cols-1">
            <div className="grid gap-2">
              <Label htmlFor="exam-difficulty">难度</Label>
              <Input id="exam-difficulty" value={difficulty} onChange={(e) => setDifficulty(e.target.value)} placeholder="例如：和真考一样 / 比真考简单一些" maxLength={100} />
            </div>
            <div className="grid gap-2">
              <Label htmlFor="exam-topic">主题</Label>
              <Input id="exam-topic" value={topic} onChange={(e) => setTopic(e.target.value)} placeholder="例如：环境与城市生活（可不填）" maxLength={200} />
            </div>
          </div>

          <div className="grid gap-2">
            <Label htmlFor="exam-requirements">其它要求</Label>
            <Textarea id="exam-requirements" value={requirements} onChange={(e) => setRequirements(e.target.value)} placeholder="例如：一共 60 分钟；阅读只要一篇；写作换成书信" rows={3} maxLength={1000} />
          </div>

          <div className="grid gap-2">
            <Label>用到的素材（可选）</Label>
            <div className="flex flex-wrap items-center gap-2">
              <Button type="button" variant="outline" size="sm" onClick={() => setPicking(true)}>
                <BookOpen />
                选择素材
              </Button>
              {materials.length > 0 && <span className="text-sm text-muted-foreground">已选 {materials.length} 份</span>}
            </div>
          </div>

          <div className="grid gap-2">
            <Label>样卷（可选）</Label>
            {replan && exam?.direction.sample && files.length === 0 && (
              <div className="max-h-48 overflow-y-auto rounded-md bg-muted/50 px-3 py-2 text-sm whitespace-pre-wrap select-text">{exam.direction.sample}</div>
            )}
            <div className="flex flex-wrap items-center gap-2">
              <Button type="button" variant="outline" size="sm" onClick={pickFiles} disabled={copyFrom !== 'none'}>
                <FileUp />
                {replan && exam?.direction.sample ? '重新上传样卷' : '上传样卷'}
              </Button>
              {files.map((f) => (
                <Badge key={f} variant="secondary" className="gap-1 font-normal">
                  <FileText />
                  {fileName(f)}
                  <button type="button" aria-label={`去掉 ${fileName(f)}`} onClick={() => setFiles((list) => list.filter((x) => x !== f))}>
                    <X className="size-3" />
                  </button>
                </Badge>
              ))}
            </div>
          </div>

          {!replan && exams.length > 0 && (
            <div className="grid gap-2">
              <Label>或者照已有试卷的结构</Label>
              <Select value={copyFrom} onValueChange={setCopyFrom}>
                <SelectTrigger className="w-80" aria-label="照已有试卷的结构">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="none">不照，由 AI 规划</SelectItem>
                  {exams.map((e) => (
                    <SelectItem key={e.id} value={String(e.id)}>
                      {e.title}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>
          )}

          {!replan && (
            <div className="grid gap-2">
              <Label htmlFor="exam-title">试卷名称（可选）</Label>
              <Input id="exam-title" value={title} onChange={(e) => setTitle(e.target.value)} placeholder="不填按参照的考试起名" maxLength={100} />
            </div>
          )}

          {error && <InlineError>{error}</InlineError>}
          <div className="flex justify-end gap-2">
            <Button
              variant="ghost"
              onClick={() => (replan && exam ? (exam.understanding && exam.sections.length > 0 ? setEditingDirection(false) : onNavigate('exam-detail', { examId: exam.id })) : onNavigate('exams'))}
            >
              取消
            </Button>
            <Button onClick={start} disabled={submitting || locked}>
              {submitting ? <Loader2 className="animate-spin" /> : copyFrom === 'none' ? <Sparkles /> : <Wand2 />}
              {replan ? '按这个方向重新规划' : copyFrom === 'none' ? (files.length > 0 ? '读样卷并规划' : '让 AI 规划') : '照这个结构新建'}
            </Button>
          </div>
        </Card>
      )}

      {exam && busy && (
        <JobPanel job={job} title={phase === 'analyze' ? '正在读样卷' : '正在规划试卷结构'} actions={{ stop: true, onBackground: () => onNavigate('exam-detail', { examId: exam.id }) }} />
      )}

      {exam && !busy && !editingDirection && (
        <>
          {error && <InlineError>{error}</InlineError>}
          {planned ? <PlanReview exam={exam} /> : <Card className="px-5 py-4 text-sm text-muted-foreground">还没有规划出结构</Card>}
          {copyFrom === 'none' && (
            <Card className="gap-3 px-5 py-4">
              <Label htmlFor="exam-feedback">哪里不对？写一句纠正，AI 按意见重新规划</Label>
              <Textarea id="exam-feedback" value={feedback} onChange={(e) => setFeedback(e.target.value)} rows={3} maxLength={1000} placeholder="例如：托福已经改版，阅读部分现在是……；听力只要两段对话" />
              <div className="flex justify-end gap-2">
                {replan && (
                  <Button variant="ghost" onClick={() => setEditingDirection(true)} disabled={locked}>
                    改出卷方向
                  </Button>
                )}
                <Button
                  variant="outline"
                  disabled={locked || (!feedback.trim() && planned === true)}
                  onClick={() =>
                    withConfirm(async () => {
                      await plan(exam.id, feedback.trim() || undefined);
                    })
                  }
                >
                  <Sparkles />
                  {feedback.trim() ? '按意见重新规划' : '重新规划'}
                </Button>
              </div>
            </Card>
          )}
          <div className="flex justify-end gap-2">
            {replan && !replanned ? (
              <Button variant="outline" onClick={() => onNavigate('exam-detail', { examId: exam.id })}>
                返回试卷
              </Button>
            ) : (
              <>
                <Button variant="ghost" onClick={() => onNavigate('exam-detail', { examId: exam.id })}>
                  先不出题，去试卷详情
                </Button>
                <Button onClick={generate} disabled={!planned}>
                  <Wand2 />
                  按这个结构出题
                </Button>
              </>
            )}
          </div>
        </>
      )}

      <AlertDialog open={confirmRun !== null} onOpenChange={(o) => !o && setConfirmRun(null)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>重新规划这份试卷？</AlertDialogTitle>
            <AlertDialogDescription>现在的结构会整体换掉，已出的 {itemCount} 道题会清掉。</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>取消</AlertDialogCancel>
            <AlertDialogAction
              onClick={() => {
                const run = confirmRun;
                setConfirmRun(null);
                if (run) void run();
              }}
            >
              重新规划
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      <MaterialPicker open={picking} value={materials} onClose={() => setPicking(false)} onChange={setMaterials} />
    </div>
  );
};
