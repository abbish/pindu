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

/** 编辑一部分：标题、说明、建议用时（分钟，空着不限；各部分都有时整张卷子按它们的总和限时）；不动题组 */
export const SectionEditDialog: React.FC<SectionEditDialogProps> = ({ section, onClose, onSaved }) => {
  const [title, setTitle] = useState('');
  const [instructions, setInstructions] = useState('');
  const [minutes, setMinutes] = useState('');
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!section) return;
    setTitle(section.title);
    setInstructions(section.instructions ?? '');
    setMinutes(section.timeLimitSec != null ? String(Math.round((section.timeLimitSec / 60) * 10) / 10) : '');
    setError(null);
  }, [section]);

  if (!section) return null;

  const save = async () => {
    if (!title.trim()) return setError('请填写标题');
    const m = minutes.trim() === '' ? null : Number(minutes);
    if (m != null && (!Number.isFinite(m) || m <= 0)) return setError('用时要大于 0，不限就空着');
    setSaving(true);
    setError(null);
    const result = await examService.updateSection({
      sectionId: section.id,
      title: title.trim(),
      instructions: instructions.trim() || null,
      timeLimitSec: m == null ? null : Math.round(m * 60),
    });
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
          <div className="grid grid-cols-[minmax(0,1fr)_8rem] gap-4">
            <div className="grid gap-2">
              <Label htmlFor="section-title">标题</Label>
              <Input id="section-title" value={title} onChange={(e) => setTitle(e.target.value)} maxLength={80} />
            </div>
            <div className="grid gap-2">
              <Label htmlFor="section-minutes">建议用时（分钟）</Label>
              <Input id="section-minutes" type="number" min={1} step={1} value={minutes} onChange={(e) => setMinutes(e.target.value)} placeholder="不限" />
            </div>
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
