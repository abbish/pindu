import React, { useCallback, useEffect, useRef, useState } from 'react';
import { useToast } from '@/components/Toast/ToastContainer';
import { openRoute, type NavigateFn, type Route, type SetupStep } from '@/navigation';
import { canOpen, refreshSetupStatus } from '@/hooks/useSetupStatus';
import { dictationService } from '@/services/dictationService';
import { promptProfileService, type PromptProfile } from '@/services/promptProfileService';
import { pronunciationService } from '@/services/pronunciationService';
import { setupService } from '@/services/setupService';
import { ttsService } from '@/services/ttsService';
import type { SetupStatus } from '@/types/setup';
import { AiStep } from './setup/AiStep';
import { DoneStep } from './setup/DoneStep';
import { LearnerStep } from './setup/LearnerStep';
import { LEAVE_MS, SetupShell, type SetupTransition } from './setup/SetupFrame';
import { SpeakStep, type SpeakModels } from './setup/SpeakStep';
import { SpeechStep, type VoiceSetup } from './setup/SpeechStep';
import { SETUP_STEPS, unfinishedSteps } from './setup/steps';
import { WelcomeStep } from './setup/WelcomeStep';

export interface SetupPageProps {
  /** 只设这一屏（「完成设置」清单、需要 AI 的入口）：设好或跳过后回到 returnTo */
  step?: SetupStep;
  /** 只设一屏时，结束后回到哪里（没有时回首页） */
  returnTo?: Route;
  /** 只设一屏、离开时 returnTo 还打不开（没连 AI 就返回）时回到哪里（没有时回首页） */
  backTo?: Route;
  onNavigate: NavigateFn;
}

const reducedMotion = () => window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false;

/**
 * 首次使用设置向导（整窗）：欢迎 → 你是谁 → 连接 AI 服务 → 朗读声音 → 开口说 → 准备好了，一屏一件事，
 * 第一屏可以「稍后设置」直接结束，中间几屏没设好时右边是「跳过」。外壳（进度圆点）一直在，只有内容按方向滑动切换；
 * 各屏要用的数据在进入向导时一起读好，换屏时不闪加载。结束时记下向导记录与还没准备好的步骤，之后不再自动打开。
 */
export const SetupPage: React.FC<SetupPageProps> = ({ step: initialStep, returnTo, backTo, onNavigate }) => {
  const toast = useToast();
  const [current, setCurrent] = useState<SetupStep>(initialStep ?? 'welcome');
  const index = Math.max(0, SETUP_STEPS.indexOf(current));
  /** 只设一屏：没有进度圆点，左边「返回」，设好或跳过都回到原处，不改向导记录 */
  const single = initialStep !== undefined && initialStep !== 'welcome' && initialStep !== 'done';
  const [transition, setTransition] = useState<SetupTransition>({ dir: 1, leaving: false });
  const leaving = useRef(false);
  const timer = useRef<number | undefined>(undefined);
  const [status, setStatus] = useState<SetupStatus | null>(null);
  const [profile, setProfile] = useState<PromptProfile | null>(null);
  const [profileError, setProfileError] = useState<string | null>(null);
  const [speak, setSpeak] = useState<SpeakModels | null>(null);
  const [speakError, setSpeakError] = useState<string | null>(null);
  const [voice, setVoice] = useState<VoiceSetup | null>(null);
  const [voiceError, setVoiceError] = useState<string | null>(null);
  const [finishing, setFinishing] = useState(false);

  const loadStatus = useCallback(async () => {
    const r = await setupService.getStatus();
    if (r.success) setStatus(r.data);
    else toast.showError('无法读取设置状态', r.error);
    return r.success ? r.data : null;
  }, [toast]);

  const loadSpeak = useCallback(async () => {
    const [d, p] = await Promise.all([dictationService.status(), pronunciationService.status()]);
    if (d.success && p.success) {
      setSpeak({ dictation: d.data, pronunciation: p.data });
      setSpeakError(null);
    } else setSpeakError(!d.success ? d.error : !p.success ? p.error : '');
  }, []);

  const loadVoice = useCallback(async () => {
    const [local, config, prefs] = await Promise.all([ttsService.localStatus(), ttsService.getTtsConfig(), ttsService.getPreferences()]);
    if (local.success && config.success && prefs.success) {
      setVoice({ local: local.data, cloud: config.data.configured, prefs: prefs.data });
      setVoiceError(null);
    } else setVoiceError(!local.success ? local.error : !config.success ? config.error : !prefs.success ? prefs.error : '');
  }, []);

  // 进入向导时把各屏要用的一起读好
  useEffect(() => {
    void promptProfileService.getProfile().then((r) => (r.success ? setProfile(r.data) : setProfileError(r.error)));
    void loadSpeak();
    void loadVoice();
  }, [loadSpeak, loadVoice]);

  // 进入每一屏时刷新现状（别的屏里刚设好的要反映出来）；读的时候保留上一次的，不闪
  useEffect(() => {
    void loadStatus();
    if (current === 'speak' || current === 'done') void loadSpeak();
    if (current === 'speech') void loadVoice();
  }, [current, loadStatus, loadSpeak, loadVoice]);

  useEffect(() => () => window.clearTimeout(timer.current), []);

  /** 当前屏（换屏、保存完才回调的「下一步」读它，不用某次渲染时的旧值） */
  const currentRef = useRef(current);
  currentRef.current = current;
  /** 从「准备好了」点「去设置」来的：这一屏做完直接回去，不再走后面几屏 */
  const fromDone = useRef(false);
  useEffect(() => {
    if (current === 'done') fromDone.current = false;
  }, [current]);

  /** 换到另一屏：旧内容先朝离开的方向滑出，再换上新内容滑入；换屏中再点不响应 */
  const go = (target: SetupStep) => {
    if (leaving.current || target === currentRef.current) return;
    const dir = SETUP_STEPS.indexOf(target) > SETUP_STEPS.indexOf(currentRef.current) ? 1 : -1;
    leaving.current = true;
    setTransition({ dir, leaving: true });
    timer.current = window.setTimeout(
      () => {
        setCurrent(target);
        setTransition({ dir, leaving: false });
        leaving.current = false;
      },
      reducedMotion() ? 0 : LEAVE_MS,
    );
  };

  /**
   * 只设一屏时回到原处（全局的设置现状先刷新，清单与需要 AI 的入口马上看到变化）：
   * 要去的页面现在打得开就去，没设好（如没连 AI 就返回）回到点进来的地方
   */
  const leave = async () => {
    void refreshSetupStatus();
    const target = returnTo && (await canOpen(returnTo)) ? returnTo : backTo;
    if (target) openRoute(onNavigate, target);
    else onNavigate('home');
  };
  /** 这一屏的下一步：只在还停在这一屏时生效（换屏后才回来的保存结果不再推着走） */
  const nextFrom = (from: SetupStep) => () => {
    if (currentRef.current !== from) return;
    if (fromDone.current) return go('done');
    go(SETUP_STEPS[Math.min(SETUP_STEPS.indexOf(from) + 1, SETUP_STEPS.length - 1)]);
  };
  const next = single ? () => void leave() : nextFrom(current);
  const back = !single && index > 0 ? () => go(SETUP_STEPS[index - 1]) : undefined;
  const refresh = () => void loadStatus();

  /** 结束向导：记下结束时刻与还没准备好的步骤，回到打开向导的地方（第一次是首页） */
  const finish = async () => {
    if (finishing) return;
    setFinishing(true);
    const latest = (await loadStatus()) ?? status;
    const saved = await setupService.updateRecord({ completed: true, skipped: latest ? unfinishedSteps(latest) : [] });
    setFinishing(false);
    if (!saved.success) toast.showError('无法保存设置向导的进度', saved.error);
    void refreshSetupStatus();
    if (returnTo) openRoute(onNavigate, returnTo);
    else onNavigate('home');
  };

  const frame = single ? { onBack: () => void leave(), backLabel: '返回', hideSkip: true } : { onBack: back };

  const content = () => {
    switch (SETUP_STEPS[index]) {
      case 'welcome':
        return <WelcomeStep onNext={next} onLater={() => void finish()} finishing={finishing} />;
      case 'learner':
        return (
          <LearnerStep {...frame} learnerSet={status?.learnerSet ?? false} profile={profile} loadError={profileError} onSaved={setProfile} onNext={next} />
        );
      case 'ai':
        return <AiStep {...frame} status={status} onNext={next} onConnected={refresh} />;
      case 'speech':
        return (
          <SpeechStep
            {...frame}
            voice={voice}
            loadError={voiceError}
            onChanged={() => {
              refresh();
              void loadVoice();
            }}
            onNext={next}
          />
        );
      case 'speak':
        return <SpeakStep {...frame} models={speak} loadError={speakError} onStarted={() => void loadSpeak()} onNext={next} />;
      default:
        return (
          <DoneStep
            onBack={back}
            status={status}
            finishing={finishing}
            onGo={(step) => {
              fromDone.current = true;
              go(step);
            }}
            onFinish={() => void finish()}
          />
        );
    }
  };

  return (
    <SetupShell index={single ? 0 : index} total={single ? 1 : SETUP_STEPS.length} transition={transition}>
      {content()}
    </SetupShell>
  );
};
