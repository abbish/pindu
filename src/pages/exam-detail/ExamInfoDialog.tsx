import React, { useEffect, useState } from 'react';
import { Loader2 } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Textarea } from '@/components/ui/textarea';
import { InlineError } from '@/components/InlineError';
import { examService } from '@/services/examService';
import type { ExamDetail } from '@/types/exam';

const TITLE_MAX = 100;
/** 考试时长上限（分钟），与后端一致 */
const MINUTES_MAX = 24 * 60;

export interface ExamInfoDialogProps {
  exam: ExamDetail;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onSaved: (exam: ExamDetail) => void;
}

/** 编辑试卷信息：名称、说明、考试时长（分钟，空着不限时；考试时整张卷子倒计时，到时只能交卷） */
export const ExamInfoDialog: React.FC<ExamInfoDialogProps> = ({ exam, open, onOpenChange, onSaved }) => {
  const [title, setTitle] = useState(exam.title);
  const [description, setDescription] = useState(exam.description ?? '');
  const [minutes, setMinutes] = useState('');
  const [titleError, setTitleError] = useState<string | null>(null);
  const [minutesError, setMinutesError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (!open) return;
    setTitle(exam.title);
    setDescription(exam.description ?? '');
    setMinutes(exam.timeLimitSec != null ? String(Math.round(exam.timeLimitSec / 60)) : '');
    setTitleError(null);
    setMinutesError(null);
    setError(null);
  }, [open, exam.title, exam.description, exam.timeLimitSec]);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    const name = title.trim();
    if (!name) {
      setTitleError('写一个名称');
      return;
    }
    setTitleError(null);
    const m = minutes.trim() === '' ? 0 : Number(minutes);
    if (!Number.isInteger(m) || m < 0 || m > MINUTES_MAX) {
      setMinutesError('考试时长写整数分钟，不限时就空着');
      return;
    }
    setMinutesError(null);
    setSaving(true);
    setError(null);
    const result = await examService.updateInfo({ examId: exam.id, title: name, description: description.trim() || null, timeLimitSec: m * 60 });
    setSaving(false);
    if (!result.success) {
      setError(result.error);
      return;
    }
    onSaved(result.data);
    onOpenChange(false);
  };

  return (
    <Dialog open={open} onOpenChange={(o) => !saving && onOpenChange(o)}>
      <DialogContent className="sm:max-w-lg">
        <form onSubmit={submit} className="grid gap-4">
          <DialogHeader>
            <DialogTitle>编辑信息</DialogTitle>
          </DialogHeader>
          <div className="space-y-2">
            <Label htmlFor="exam-title">名称</Label>
            <Input id="exam-title" value={title} maxLength={TITLE_MAX} onChange={(e) => setTitle(e.target.value)} aria-invalid={titleError ? true : undefined} autoFocus />
            {titleError && <p className="text-xs text-destructive">{titleError}</p>}
          </div>
          <div className="space-y-2">
            <Label htmlFor="exam-description">说明</Label>
            <Textarea id="exam-description" rows={3} value={description} onChange={(e) => setDescription(e.target.value)} />
          </div>
          <div className="space-y-2">
            <Label htmlFor="exam-minutes">考试时长（分钟）</Label>
            <Input
              id="exam-minutes"
              type="number"
              min={1}
              max={MINUTES_MAX}
              step={1}
              className="w-40 tabular-nums"
              value={minutes}
              onChange={(e) => setMinutes(e.target.value)}
              placeholder="不限时"
              aria-invalid={minutesError ? true : undefined}
            />
            {minutesError && <p className="text-xs text-destructive">{minutesError}</p>}
          </div>
          {error && <InlineError title="无法保存">{error}</InlineError>}
          <DialogFooter>
            <Button type="button" variant="outline" onClick={() => onOpenChange(false)} disabled={saving}>
              取消
            </Button>
            <Button type="submit" disabled={saving}>
              {saving && <Loader2 className="animate-spin" />}
              保存
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
};
