import React, { useEffect, useState } from 'react';
import { Loader2 } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Textarea } from '@/components/ui/textarea';
import { InlineError } from '@/components/InlineError';
import { examService } from '@/services/examService';
import type { ExamDetail, ExamSectionDetail } from '@/types/exam';

export interface SectionEditDialogProps {
  section: ExamSectionDetail | null;
  onClose: () => void;
  onSaved: (exam: ExamDetail) => void;
}

/** 编辑一部分：标题与说明；不动题组（考试时长在「编辑信息」里，按整张卷子算） */
export const SectionEditDialog: React.FC<SectionEditDialogProps> = ({ section, onClose, onSaved }) => {
  const [title, setTitle] = useState('');
  const [instructions, setInstructions] = useState('');
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!section) return;
    setTitle(section.title);
    setInstructions(section.instructions ?? '');
    setError(null);
  }, [section]);

  if (!section) return null;

  const save = async () => {
    if (!title.trim()) return setError('请填写标题');
    setSaving(true);
    setError(null);
    const result = await examService.updateSection({ sectionId: section.id, title: title.trim(), instructions: instructions.trim() || null });
    setSaving(false);
    if (!result.success) return setError(result.error);
    onSaved(result.data);
  };

  return (
    <Dialog open onOpenChange={(o) => !o && !saving && onClose()}>
      <DialogContent className="flex max-h-[85vh] flex-col sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle>编辑这一部分</DialogTitle>
        </DialogHeader>
        <div className="-mx-6 flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto px-6">
          <div className="grid gap-2">
            <Label htmlFor="section-title">标题</Label>
            <Input id="section-title" value={title} onChange={(e) => setTitle(e.target.value)} maxLength={80} />
          </div>
          <div className="grid gap-2">
            <Label htmlFor="section-instructions">说明</Label>
            <Textarea id="section-instructions" rows={5} value={instructions} onChange={(e) => setInstructions(e.target.value)} />
          </div>
          {error && <InlineError title="无法保存">{error}</InlineError>}
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={onClose} disabled={saving}>
            取消
          </Button>
          <Button onClick={() => void save()} disabled={saving}>
            {saving && <Loader2 className="animate-spin" />}
            保存
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
};
