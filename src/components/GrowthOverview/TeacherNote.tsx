import React, { useEffect, useRef, useState } from 'react';
import { GraduationCap, Loader2, MessageCircle, RefreshCw } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Card } from '@/components/ui/card';
import { Skeleton } from '@/components/ui/skeleton';
import { useToast } from '@/components/Toast/ToastContainer';
import { studyService } from '@/services/studyService';
import { formatDate } from '@/utils/datetime';
import type { NavigateFn } from '@/navigation';
import type { GrowthNoteState } from '@/types/study';

export interface TeacherNoteProps {
  onNavigate?: NavigateFn;
  /** 没配 AI、或者老师还没写出来时显示的（规则算的进步之星） */
  fallback: React.ReactNode;
}

/**
 * 首页的「AI 老师的观察」（D89）：AI 老师看过学习记录后写的两三句鼓励与提点。
 * 打开时先显示存着的那段；学习记录有变化、该重写时在后台让老师重写，写好了换上。
 */
export const TeacherNote: React.FC<TeacherNoteProps> = ({ onNavigate, fallback }) => {
  const [state, setState] = useState<GrowthNoteState | null>(null);
  const [writing, setWriting] = useState(false);
  const [failed, setFailed] = useState(false);
  const alive = useRef(true);
  const toast = useToast();

  const write = async (force: boolean) => {
    setWriting(true);
    const result = await studyService.refreshGrowthNote(force);
    if (!alive.current) return;
    setWriting(false);
    if (result.success) {
      setState((cur) => (cur ? { ...cur, note: result.data, stale: false } : cur));
      setFailed(false);
    } else {
      setFailed(true);
      if (force) toast.showError('无法换一段', result.error);
    }
  };

  useEffect(() => {
    alive.current = true;
    void (async () => {
      const result = await studyService.getGrowthNote();
      if (!alive.current || !result.success) {
        if (alive.current) setFailed(true);
        return;
      }
      setState(result.data);
      // stale：该重写了（没写过也算）；刚刚没写成时后端在一段时间内不再报 stale，免得每次打开首页都去调 AI
      if (result.data.available && result.data.stale) void write(false);
    })();
    return () => {
      alive.current = false;
    };
    // 只在打开首页时读一次
  }, []);

  const note = state?.note ?? null;
  // 没配 AI，或者一段都没写出来：沿用规则算的进步之星
  if ((state && !state.available) || (!note && !writing && (failed || (state && !state.stale)))) return <>{fallback}</>;

  const title = state?.teacherName ? `${state.teacherName}的观察` : 'AI 老师的观察';
  const chat = () => {
    if (!note) return;
    onNavigate?.('tutor', { prompt: `你在首页对我说：「${note.text}」我想跟你聊聊。`, at: Date.now() });
  };

  return (
    <Card className="gap-3 px-5 py-4">
      <div className="flex items-center gap-2">
        <GraduationCap className="size-5 text-chart-3" />
        <span className="font-medium">{title}</span>
        {writing && note && <Loader2 className="size-3.5 animate-spin text-muted-foreground" aria-label="老师在看你的新记录" />}
      </div>
      {note ? (
        <p className="text-sm leading-relaxed">{note.text}</p>
      ) : (
        <div className="flex flex-col gap-2" aria-label="老师正在看你的学习记录">
          <Skeleton className="h-4 w-full" />
          <Skeleton className="h-4 w-5/6" />
          <span className="text-xs text-muted-foreground">老师正在看你的学习记录…</span>
        </div>
      )}
      {note && (
        <div className="mt-auto flex items-center gap-1 text-xs text-muted-foreground">
          <span className="mr-auto">{formatDate(note.generatedAt)}</span>
          <Button variant="ghost" size="sm" className="h-7 px-2 text-xs" disabled={writing} onClick={() => void write(true)}>
            <RefreshCw className="size-3.5" />
            换一换
          </Button>
          <Button variant="ghost" size="sm" className="h-7 px-2 text-xs" onClick={chat}>
            <MessageCircle className="size-3.5" />
            跟老师聊聊
          </Button>
        </div>
      )}
    </Card>
  );
};
