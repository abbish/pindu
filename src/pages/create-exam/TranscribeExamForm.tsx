import React, { useEffect, useState } from 'react';
import { open as openFileDialog } from '@tauri-apps/plugin-dialog';
import { ArrowDown, ArrowUp, FileText, FileUp, Image as ImageIcon, Loader2, ScanText, X } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Card } from '@/components/ui/card';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Textarea } from '@/components/ui/textarea';
import { InlineError } from '@/components/InlineError';
import { JobPanel, jobErrorText } from '@/components/Jobs';
import { useToast } from '@/components/Toast/ToastContainer';
import { useJob } from '@/hooks/useJobs';
import { examService } from '@/services/examService';
import type { NavigateFn } from '@/navigation';

export interface TranscribeExamFormProps {
  onNavigate: NavigateFn;
}

/** 原卷可以是 PDF、照片 / 扫描图片或 Word */
const SOURCE_EXTENSIONS = ['pdf', 'png', 'jpg', 'jpeg', 'webp', 'gif', 'docx'];
const IMAGE_EXTENSIONS = ['png', 'jpg', 'jpeg', 'webp', 'gif'];
/** 与后端 exam_source::MAX_FILES 一致 */
const MAX_FILES = 30;
/** 与后端 exam_transcription::NOTE_MAX 一致 */
const NOTE_MAX = 500;

const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;
const isImage = (path: string) => IMAGE_EXTENSIONS.includes(path.split('.').pop()?.toLowerCase() ?? '');

/** 换一下顺序（页序就是文件的顺序） */
export function moveFile(files: string[], from: number, to: number): string[] {
  if (to < 0 || to >= files.length || from === to) return files;
  const next = [...files];
  const [f] = next.splice(from, 1);
  next.splice(to, 0, f);
  return next;
}

/**
 * 照原卷录入（D91）：选原卷文件（顺序就是页序）、可选的名称与补充要求 → 开始录入（后台任务）。
 * 录入时显示进度，可以停止或在后台继续；录完到试卷详情核对。
 */
export const TranscribeExamForm: React.FC<TranscribeExamFormProps> = ({ onNavigate }) => {
  const toast = useToast();
  const [files, setFiles] = useState<string[]>([]);
  const [title, setTitle] = useState('');
  const [note, setNote] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [jobId, setJobId] = useState<string | null>(null);
  const job = useJob(jobId);
  const examId = (job?.link?.params as { examId?: number } | null | undefined)?.examId;

  // 录完：到试卷详情核对；没录成：留在这里，文件还在，可以改了说明再试
  useEffect(() => {
    if (!job || job.status === 'queued' || job.status === 'running') return;
    if (job.status === 'succeeded') {
      const r = job.result as { failed?: number } | null;
      if (r?.failed) toast.showError(`有 ${r.failed} 组没录好`, '在试卷结构里看原因，可以重录这一组');
      else toast.showSuccess('已录入原卷');
      if (examId) onNavigate('exam-detail', { examId });
      return;
    }
    setError(job.status === 'failed' ? jobErrorText(job) : null);
    setJobId(null);
  }, [job?.status]);

  const pickFiles = async () => {
    const picked = await openFileDialog({ multiple: true, filters: [{ name: '原卷（PDF、图片、Word）', extensions: SOURCE_EXTENSIONS }] });
    if (!picked) return;
    const list = Array.isArray(picked) ? picked : [picked];
    setFiles((old) => [...old, ...list.filter((f) => !old.includes(f))].slice(0, MAX_FILES));
  };

  const start = async () => {
    if (files.length === 0) {
      setError('请先选择原卷文件');
      return;
    }
    setError(null);
    setSubmitting(true);
    const result = await examService.startTranscription({ files, title: title.trim() || null, note: note.trim() || null });
    setSubmitting(false);
    if (!result.success) {
      setError(result.error);
      return;
    }
    setJobId(result.data);
  };

  if (jobId) {
    return (
      <JobPanel
        job={job}
        title="正在录入原卷"
        actions={{ stop: true, onBackground: examId ? () => onNavigate('exam-detail', { examId }) : () => onNavigate('exams') }}
      />
    );
  }

  return (
    <Card className="gap-5 px-6 py-5">
      <div className="grid gap-2">
        <Label>原卷</Label>
        {files.length > 0 && (
          <ol className="flex flex-col gap-1" aria-label="原卷文件（按页序）">
            {files.map((f, i) => (
              <li key={f} className="flex items-center gap-2 rounded-md border px-3 py-1.5 text-sm">
                <span className="w-5 shrink-0 text-xs text-muted-foreground tabular-nums">{i + 1}</span>
                {isImage(f) ? <ImageIcon className="size-4 shrink-0 text-muted-foreground" /> : <FileText className="size-4 shrink-0 text-muted-foreground" />}
                <span className="min-w-0 flex-1 truncate" title={f}>
                  {fileName(f)}
                </span>
                <Button variant="ghost" size="icon-sm" aria-label={`上移 ${fileName(f)}`} disabled={i === 0} onClick={() => setFiles((l) => moveFile(l, i, i - 1))}>
                  <ArrowUp />
                </Button>
                <Button variant="ghost" size="icon-sm" aria-label={`下移 ${fileName(f)}`} disabled={i === files.length - 1} onClick={() => setFiles((l) => moveFile(l, i, i + 1))}>
                  <ArrowDown />
                </Button>
                <Button variant="ghost" size="icon-sm" aria-label={`去掉 ${fileName(f)}`} onClick={() => setFiles((l) => l.filter((x) => x !== f))}>
                  <X />
                </Button>
              </li>
            ))}
          </ol>
        )}
        <div className="flex flex-wrap items-center gap-2">
          <Button type="button" variant="outline" size="sm" onClick={() => void pickFiles()} disabled={files.length >= MAX_FILES}>
            <FileUp />
            {files.length > 0 ? '再加文件' : '选择文件'}
          </Button>
        </div>
      </div>

      <div className="grid gap-2">
        <Label htmlFor="transcribe-title">试卷名称</Label>
        <Input id="transcribe-title" value={title} onChange={(e) => setTitle(e.target.value)} placeholder="不填就用原卷上的标题" maxLength={100} />
      </div>

      <div className="grid gap-2">
        <Label htmlFor="transcribe-note">补充要求</Label>
        <Textarea id="transcribe-note" value={note} onChange={(e) => setNote(e.target.value)} rows={2} maxLength={NOTE_MAX} placeholder="例如：答案在最后一页；第 3 页不用录" />
      </div>

      {error && <InlineError title="无法录入原卷">{error}</InlineError>}
      <div className="flex justify-end gap-2">
        <Button variant="ghost" onClick={() => onNavigate('exams')}>
          取消
        </Button>
        <Button onClick={() => void start()} disabled={submitting}>
          {submitting ? <Loader2 className="animate-spin" /> : <ScanText />}
          开始录入
        </Button>
      </div>
    </Card>
  );
};
