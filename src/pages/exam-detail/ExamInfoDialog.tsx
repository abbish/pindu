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

export interface ExamInfoDialogProps {
  exam: ExamDetail;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onSaved: (exam: ExamDetail) => void;
}

/** 改试卷的名称与说明 */
export const ExamInfoDialog: React.FC<ExamInfoDialogProps> = ({ exam, open, onOpenChange, onSaved }) => {
  const [title, setTitle] = useState(exam.title);
  const [description, setDescription] = useState(exam.description ?? '');
  const [titleError, setTitleError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (!open) return;
    setTitle(exam.title);
    setDescription(exam.description ?? '');
    setTitleError(null);
    setError(null);
  }, [open, exam.title, exam.description]);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    const name = title.trim();
    if (!name) {
      setTitleError('写一个名称');
      return;
    }
    setTitleError(null);
    setSaving(true);
    setError(null);
    const result = await examService.updateInfo({ examId: exam.id, title: name, description: description.trim() || null });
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
            <DialogTitle>改名与说明</DialogTitle>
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
