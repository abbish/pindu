import React, { useEffect, useState } from 'react';
import { open as openFileDialog } from '@tauri-apps/plugin-dialog';
import { FileUp, Loader2, Save, Sparkles } from 'lucide-react';
import {
  AlertDialog,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import { Button } from '@/components/ui/button';
import { Card } from '@/components/ui/card';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Textarea } from '@/components/ui/textarea';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import { InlineError } from '@/components/InlineError';
import { useToast } from '@/components/Toast/ToastContainer';
import { examService } from '@/services/examService';
import { SKILL_LABEL, type ExamDetail, type ExamDirection, type Skill } from '@/types/exam';
import type { MaterialTitles } from './useMaterialTitles';

export interface ExamDirectionTabProps {
  exam: ExamDetail;
  titles: MaterialTitles;
  /** 有规划 / 出题 / 样卷分析在跑 */
  busy: boolean;
  onChanged: (exam: ExamDetail) => void;
  /** 开始规划（带修改意见时按意见改）；失败原因由这里显示 */
  onStartPlanning: (feedback?: string) => Promise<string | null>;
  /** 开始分析样卷；失败原因由这里显示 */
  onStartAnalysis: (files: string[]) => Promise<string | null>;
}

/** 表单里能改的出卷方向（样卷与素材另有入口，原样保留） */
type DirectionForm = Pick<ExamDirection, 'examStyle' | 'skills' | 'difficulty' | 'topic' | 'requirements'>;

const SKILLS = Object.keys(SKILL_LABEL) as Skill[];

const formOf = (d: ExamDirection): DirectionForm => ({ examStyle: d.examStyle, skills: d.skills, difficulty: d.difficulty, topic: d.topic, requirements: d.requirements });
const blankToNull = (s: string | null) => (s && s.trim() ? s.trim() : null);
const normalize = (f: DirectionForm): DirectionForm => ({
  examStyle: blankToNull(f.examStyle),
  skills: SKILLS.filter((s) => f.skills.includes(s)),
  difficulty: blankToNull(f.difficulty),
  topic: blankToNull(f.topic),
  requirements: blankToNull(f.requirements),
});
const sameForm = (a: DirectionForm, b: DirectionForm) => JSON.stringify(normalize(a)) === JSON.stringify(normalize(b));

/** 样卷可选的文件 */
const SAMPLE_FILTERS = [{ name: '样卷（PDF、图片、Word）', extensions: ['pdf', 'png', 'jpg', 'jpeg', 'webp', 'docx'] }];

/**
 * 「出卷方向」页签：参照的考试、技能、难度、主题、其它要求（显式保存）；样卷的结构只读，可重新上传；
 * 按方向或按修改意见重新规划（先确认：结构整体替换、已出的题清掉）。
 */
export const ExamDirectionTab: React.FC<ExamDirectionTabProps> = ({ exam, titles, busy, onChanged, onStartPlanning, onStartAnalysis }) => {
  const toast = useToast();
  const [form, setForm] = useState<DirectionForm>(() => formOf(exam.direction));
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [feedback, setFeedback] = useState('');
  const [feedbackError, setFeedbackError] = useState<string | null>(null);
  /** 等确认的重新规划：direction 按方向 / feedback 按意见 */
  const [confirming, setConfirming] = useState<'direction' | 'feedback' | null>(null);
  const [planBusy, setPlanBusy] = useState(false);
  const [planError, setPlanError] = useState<string | null>(null);
  const [analysisError, setAnalysisError] = useState<string | null>(null);

  const saved = formOf(exam.direction);
  const dirty = !sameForm(form, saved);
  // 试卷重新读到了（如样卷分析改了方向）：没改过的表单跟着更新
  const savedKey = JSON.stringify(normalize(saved));
  useEffect(() => {
    if (!dirty) setForm(formOf(exam.direction));
    // 只在保存的方向变化时同步
  }, [savedKey]);

  const set = <K extends keyof DirectionForm>(key: K, value: DirectionForm[K]) => setForm((f) => ({ ...f, [key]: value }));

  /** 保存方向；成功返回 true */
  const save = async (): Promise<boolean> => {
    setSaving(true);
    setSaveError(null);
    const result = await examService.updateDirection({ examId: exam.id, direction: { ...exam.direction, ...normalize(form) } });
    setSaving(false);
    if (!result.success) {
      setSaveError(result.error);
      return false;
    }
    onChanged(result.data);
    setForm(formOf(result.data.direction));
    return true;
  };

  const itemCount = exam.sections.reduce((sum, s) => sum + s.groups.reduce((n, g) => n + g.items.length, 0), 0);

  const askPlan = (kind: 'direction' | 'feedback') => {
    if (kind === 'feedback' && !feedback.trim()) {
      setFeedbackError('写下要怎么改');
      return;
    }
    setFeedbackError(null);
    setPlanError(null);
    // 还没有结构时没有什么会被替换，直接开始
    if (exam.sections.length === 0) void runPlan(kind);
    else setConfirming(kind);
  };

  const runPlan = async (kind: 'direction' | 'feedback') => {
    setPlanBusy(true);
    setPlanError(null);
    // 按方向规划：方向改过没保存的先保存
    if (kind === 'direction' && dirty && !(await save())) {
      setPlanBusy(false);
      setConfirming(null);
      return;
    }
    const error = await onStartPlanning(kind === 'feedback' ? feedback.trim() : undefined);
    setPlanBusy(false);
    if (error) {
      setPlanError(error);
      return;
    }
    setConfirming(null);
    if (kind === 'feedback') setFeedback('');
  };

  const uploadSample = async () => {
    const picked = await openFileDialog({ multiple: true, directory: false, title: '选择样卷', filters: SAMPLE_FILTERS });
    if (!picked) return;
    const files = Array.isArray(picked) ? picked : [picked];
    if (files.length === 0) return;
    setAnalysisError(null);
    const error = await onStartAnalysis(files);
    if (error) setAnalysisError(error);
  };

  const materials = exam.direction.materials;

  return (
    <div className="grid grid-cols-[minmax(0,1fr)_minmax(0,0.8fr)] items-start gap-6">
      <Card className="gap-5 p-5">
        <h2 className="text-sm font-semibold">出卷方向</h2>
        <div className="space-y-2">
          <Label htmlFor="dir-style">参照的考试</Label>
          <Input id="dir-style" value={form.examStyle ?? ''} onChange={(e) => set('examStyle', e.target.value)} placeholder="例如：雅思学术类" />
        </div>
        <div className="space-y-2">
          <Label>技能</Label>
          <ToggleGroup type="multiple" value={form.skills} onValueChange={(v) => set('skills', v as Skill[])} variant="outline" className="flex-wrap" aria-label="技能">
            {SKILLS.map((s) => (
              <ToggleGroupItem key={s} value={s} className="px-3">
                {SKILL_LABEL[s]}
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
        </div>
        <div className="grid grid-cols-2 gap-4">
          <div className="space-y-2">
            <Label htmlFor="dir-difficulty">难度</Label>
            <Input id="dir-difficulty" value={form.difficulty ?? ''} onChange={(e) => set('difficulty', e.target.value)} placeholder="例如：6.5 分左右" />
          </div>
          <div className="space-y-2">
            <Label htmlFor="dir-topic">主题</Label>
            <Input id="dir-topic" value={form.topic ?? ''} onChange={(e) => set('topic', e.target.value)} placeholder="例如：环境与科技" />
          </div>
        </div>
        <div className="space-y-2">
          <Label htmlFor="dir-req">其它要求</Label>
          <Textarea id="dir-req" rows={4} value={form.requirements ?? ''} onChange={(e) => set('requirements', e.target.value)} placeholder="例如：只考听力和阅读，一个小时内做完" />
        </div>
        {materials.length > 0 && (
          <div className="space-y-1.5">
            <Label>选用的素材</Label>
            <div className="flex flex-wrap gap-1.5 text-xs">
              {materials.map((m) => {
                const title = m.kind === 'passage' ? titles.passages[m.id]?.title : titles.books[m.id];
                return (
                  <span key={`${m.kind}-${m.id}`} className="rounded-full bg-muted px-2 py-0.5">
                    {title ?? (title === null ? '素材已删除' : '…')}
                  </span>
                );
              })}
            </div>
          </div>
        )}
        {saveError && <InlineError title="无法保存出卷方向">{saveError}</InlineError>}
        <div className="flex justify-end gap-2">
          {dirty && (
            <Button variant="ghost" onClick={() => setForm(saved)} disabled={saving}>
              还原
            </Button>
          )}
          <Button
            variant="outline"
            onClick={async () => {
              if (await save()) toast.showSuccess('已保存出卷方向');
            }}
            disabled={saving || !dirty}
          >
            {saving ? <Loader2 className="animate-spin" /> : <Save />}
            保存
          </Button>
        </div>
      </Card>

      <div className="flex flex-col gap-4">
        <Card className="gap-3 p-5">
          <div className="flex items-center justify-between gap-2">
            <h2 className="text-sm font-semibold">样卷</h2>
            <Button variant="outline" size="sm" onClick={() => void uploadSample()} disabled={busy}>
              <FileUp />
              {exam.direction.sample ? '重新上传样卷' : '上传样卷'}
            </Button>
          </div>
          {exam.direction.sample ? (
            <div className="max-h-72 overflow-y-auto rounded-md bg-muted/50 px-3 py-2 text-sm whitespace-pre-wrap select-text">{exam.direction.sample}</div>
          ) : (
            <p className="text-sm text-muted-foreground">还没有样卷</p>
          )}
          {analysisError && <InlineError title="无法分析样卷">{analysisError}</InlineError>}
        </Card>

        <Card className="gap-3 p-5">
          <h2 className="text-sm font-semibold">重新规划</h2>
          <div className="space-y-2">
            <Label htmlFor="dir-feedback" className="sr-only">
              修改意见
            </Label>
            <Textarea
              id="dir-feedback"
              rows={3}
              value={feedback}
              onChange={(e) => setFeedback(e.target.value)}
              placeholder="例如：阅读少一篇，多加一组听力填空"
              aria-invalid={feedbackError ? true : undefined}
            />
            {feedbackError && <p className="text-xs text-destructive">{feedbackError}</p>}
          </div>
          {planError && !confirming && <InlineError title="无法开始规划">{planError}</InlineError>}
          <div className="flex justify-end gap-2">
            <Button variant="outline" onClick={() => askPlan('direction')} disabled={busy || planBusy}>
              按方向重新规划
            </Button>
            <Button onClick={() => askPlan('feedback')} disabled={busy || planBusy}>
              {planBusy && !confirming ? <Loader2 className="animate-spin" /> : <Sparkles />}
              按意见重新规划
            </Button>
          </div>
        </Card>
      </div>

      <AlertDialog open={confirming !== null} onOpenChange={(o) => !o && !planBusy && setConfirming(null)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>重新规划这份试卷？</AlertDialogTitle>
            <AlertDialogDescription>
              现在的结构会整体换掉{itemCount > 0 ? `，已出的 ${itemCount} 道题会清掉` : ''}。
            </AlertDialogDescription>
          </AlertDialogHeader>
          {planError && <InlineError title="无法开始规划">{planError}</InlineError>}
          <AlertDialogFooter>
            <AlertDialogCancel disabled={planBusy}>取消</AlertDialogCancel>
            <Button variant="destructive" onClick={() => confirming && void runPlan(confirming)} disabled={planBusy}>
              {planBusy && <Loader2 className="animate-spin" />}
              重新规划
            </Button>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
};
