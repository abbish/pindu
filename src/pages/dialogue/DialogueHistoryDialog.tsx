import React, { useEffect, useState } from 'react';
import { ChevronRight, Loader2 } from 'lucide-react';
import { Dialog, DialogContent, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { InlineError } from '@/components/InlineError';
import { dialogueService } from '@/services/dialogueService';
import type { DialogueKind, DialogueSession } from '@/types/dialogue';
import { wordState } from '@/utils/dialogueTranscript';
import { durationText } from '@/utils/callSpeech';
import { formatDateTime } from '@/utils/datetime';

/** 一份素材的对话练习记录：点一次打开它的小结（没有小结的可以再请老师总结） */
export const DialogueHistoryDialog: React.FC<{
  open: boolean;
  onOpenChange: (open: boolean) => void;
  kind: DialogueKind;
  refId: number;
  onOpenRecord: (dialogueId: string) => void;
}> = ({ open, onOpenChange, kind, refId, onOpenRecord }) => {
  const [records, setRecords] = useState<DialogueSession[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setRecords(null);
    setError(null);
    void dialogueService.history(kind, refId).then((r) => (r.success ? setRecords(r.data) : setError(r.error)));
  }, [open, kind, refId]);

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>对话练习记录</DialogTitle>
        </DialogHeader>
        {error ? (
          <InlineError title="无法读取记录">{error}</InlineError>
        ) : !records ? (
          <div className="flex h-24 items-center justify-center text-muted-foreground">
            <Loader2 className="size-5 animate-spin" />
          </div>
        ) : records.length === 0 ? (
          <p className="py-6 text-center text-sm text-muted-foreground">还没有对话练习。</p>
        ) : (
          <ul className="-mx-2 flex max-h-96 flex-col overflow-y-auto">
            {records.map((r) => {
              const used = r.targets.filter((t) => wordState(t.word, r.uses) !== 'unused').length;
              return (
                <li key={r.id}>
                  <button
                    type="button"
                    className="flex w-full items-center gap-3 rounded-md px-2 py-2 text-left text-sm hover:bg-muted"
                    onClick={() => onOpenRecord(r.id)}
                  >
                    <span className="min-w-0 flex-1">
                      <span className="block">{formatDateTime(r.startedAt)}</span>
                      <span className="block text-xs text-muted-foreground">
                        {r.activeMs > 0 && `${durationText(r.activeMs)} · `}
                        {r.sentences} 句 · 用上 {used}/{r.targets.length} 个词{r.summary ? '' : ' · 没有小结'}
                      </span>
                    </span>
                    <ChevronRight className="size-4 text-muted-foreground" />
                  </button>
                </li>
              );
            })}
          </ul>
        )}
      </DialogContent>
    </Dialog>
  );
};
