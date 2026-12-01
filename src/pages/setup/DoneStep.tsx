import React from 'react';
import { CircleCheck } from 'lucide-react';
import { Skeleton } from '@/components/ui/skeleton';
import { useJobs } from '@/hooks/useJobs';
import { isJobActive } from '@/types/job';
import type { SetupStep } from '@/navigation';
import type { SetupStatus } from '@/types/setup';
import { LOCAL_VOICE_JOB } from '../settings/LocalVoiceSection';
import { SetupField, SetupFrame, type SetupFrameProps } from './SetupFrame';
import { StatusList, statusItems } from './StatusList';

export interface DoneStepProps extends Pick<SetupFrameProps, 'onBack'> {
  status: SetupStatus | null;
  finishing: boolean;
  onGo: (step: SetupStep) => void;
  /** 结束向导 */
  onFinish: () => void;
}

/** 准备好了：各项现状（没设置的点「去设置」滑回那一屏，设好后回到这里）+「开始使用」 */
export const DoneStep: React.FC<DoneStepProps> = ({ status, finishing, onGo, onFinish, ...frame }) => {
  const jobs = useJobs();
  const speakDownloading = jobs.some((j) => (j.kind === 'dictation_model' || j.kind === 'pronunciation_model') && isJobActive(j));
  const speechDownloading = jobs.some((j) => j.kind === LOCAL_VOICE_JOB && isJobActive(j));
  return (
    <SetupFrame
      {...frame}
      icon={<CircleCheck />}
      title="准备好了"
      description="这些随时可以在「设置」里修改"
      primary={{ label: '开始使用', onClick: onFinish, busy: finishing }}
    >
      <SetupField label="设置情况">
        {status ? <StatusList items={statusItems(status, speakDownloading, speechDownloading)} onGo={onGo} /> : <Skeleton className="h-48 rounded-xl" />}
      </SetupField>
    </SetupFrame>
  );
};
