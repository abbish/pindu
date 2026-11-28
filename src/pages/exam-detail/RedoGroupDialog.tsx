import React, { useEffect, useState } from 'react';
import { Loader2 } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Label } from '@/components/ui/label';
import { Textarea } from '@/components/ui/textarea';
import type { ExamGroupDetail } from '@/types/exam';

export interface RedoGroupDialogProps {
  group: ExamGroupDetail | null;
  onClose: () => void;
  /** 开始重新录入；成功返回 true */
  onSubmit: (note: string | null) => Promise<boolean>;
}

/** 照原卷录入的试卷：重新录入一组，可以写一句哪里不对 */
export const RedoGroupDialog: React.FC<RedoGroupDialogProps> = ({ group, onClose, onSubmit }) => {
  const [note, setNote] = useState('');
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (group) setNote('');
  }, [group]);
  if (!group) return null;
  const submit = async () => {
    setBusy(true);
    await onSubmit(note.trim() || null);
    setBusy(false);
  };
  return (
    <Dialog open onOpenChange={(o) => !o && !busy && onClose()}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>重新录入「{group.typeName}」</DialogTitle>
        </DialogHeader>
        <div className="grid gap-2">
          <Label htmlFor="redo-note">补充要求</Label>
          <Textarea id="redo-note" rows={3} value={note} onChange={(e) => setNote(e.target.value)} maxLength={500} placeholder="例如：第 5 题的选项抄错了" />
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={onClose} disabled={busy}>
            取消
          </Button>
          <Button onClick={() => void submit()} disabled={busy}>
            {busy && <Loader2 className="animate-spin" />}
            重新录入
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
};
