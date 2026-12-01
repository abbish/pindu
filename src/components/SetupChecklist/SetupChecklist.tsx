import React, { useState } from 'react';
import { Button } from '@/components/ui/button';
import { useToast } from '@/components/Toast/ToastContainer';
import { refreshSetupStatus, useSetupStatus } from '@/hooks/useSetupStatus';
import { useJobs } from '@/hooks/useJobs';
import type { NavigateFn, Route } from '@/navigation';
import { StatusList, statusItems } from '@/pages/setup/StatusList';
import { setupService } from '@/services/setupService';
import { isJobActive } from '@/types/job';

export interface SetupChecklistProps {
  onNavigate: NavigateFn;
  /** 在设置向导里设好（或跳过）以后回到哪里 */
  returnTo: Route;
  /** 首页：可以「不再提示」；设置页：一直显示没设好的项 */
  dismissible?: boolean;
}

const SPEAK_JOBS = new Set(['dictation_model', 'pronunciation_model']);

/**
 * 「完成设置」清单：只列还没设好的几项（AI 服务、朗读、开口说；正在后台下载的显示进度状态），
 * 「去设置」打开设置向导的那一屏，设好后回到原处。全部设好后不显示。
 */
export const SetupChecklist: React.FC<SetupChecklistProps> = ({ onNavigate, returnTo, dismissible = false }) => {
  const status = useSetupStatus();
  const jobs = useJobs();
  const toast = useToast();
  const [hiding, setHiding] = useState(false);
  if (!status || (dismissible && status.record.dismissedAt)) return null;

  const active = (kinds: (kind: string) => boolean) => jobs.some((j) => kinds(j.kind) && isJobActive(j));
  const items = statusItems(
    status,
    active((k) => SPEAK_JOBS.has(k)),
    active((k) => k === 'local_tts_model')
  ).filter((item) => item.key !== 'learner' && (item.state === 'todo' || item.state === 'downloading'));
  if (items.length === 0) return null;

  const dismiss = async () => {
    setHiding(true);
    const r = await setupService.updateRecord({ dismissed: true });
    setHiding(false);
    if (!r.success) return toast.showError('无法隐藏完成设置', r.error);
    void refreshSetupStatus();
  };

  return (
    <section aria-label="完成设置" className="flex flex-col gap-2">
      <div className="flex min-h-8 items-center gap-2">
        <h2 className="text-sm font-medium">完成设置</h2>
        {dismissible && (
          <Button variant="ghost" size="sm" className="ml-auto text-muted-foreground" disabled={hiding} onClick={() => void dismiss()}>
            不再提示
          </Button>
        )}
      </div>
      <StatusList items={items} onGo={(step) => onNavigate('setup', { step, returnTo })} />
    </section>
  );
};
