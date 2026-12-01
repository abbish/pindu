import { useState, useCallback, useEffect } from 'react';
import { ErrorBoundary, ToastProvider } from './components';
import { TooltipProvider } from '@/components/ui/tooltip';
import { AppShell } from './components/AppShell/AppShell';
import { DevTools } from './components/DevTools';
import { JobCenter } from './components/Jobs';
import { TutorBridge } from './components/TutorBridge';
import { LanPairRequest, LanTransferOffer } from './components/LanPairRequest';
import { SendToDeviceHost } from './components/SendToDevice';
import { StartupGate } from './components/StartupGate';
import { UpdateWatcher } from './components/UpdateBanner';
import { HomePage } from './pages/HomePage';
import { StudyPlansPage } from './pages/StudyPlansPage';
import { CreatePlanHost } from './pages/create-plan/CreatePlanHost';
import { NeedsAiSetupHost } from './components/NeedsAiSetup';
import { canOpen, needsAi, requestAiSetup } from './hooks/useSetupStatus';
import { BadgesPage } from './pages/BadgesPage';
import { BadgeCelebration } from './components/Badges';
import { PlanDetailPage } from './pages/PlanDetailPage';
import { WordBookPage } from './pages/WordBookPage';
import { WordBookDetailPage } from './pages/WordBookDetailPage';
import { WordPracticePage } from './pages/WordPracticePage';
import { WordDictationPage } from './pages/WordDictationPage';
import { DialoguePracticePage } from './pages/DialoguePracticePage';
import { TodaySummaryPage } from './pages/TodaySummaryPage';
import { PracticeResultPage } from './pages/PracticeResultPage';
import { CalendarPage } from './pages/CalendarPage';
import { TutorPage } from './pages/TutorPage';
import { SettingsPage } from './pages/SettingsPage';
import { JobsPage } from './pages/JobsPage';
import { PracticeRecordsPage } from './pages/PracticeRecordsPage';
import { PassagePracticePage } from './pages/PassagePracticePage';
import { PassageLibraryPage } from './pages/PassageLibraryPage';
import { CreatePassagePage } from './pages/CreatePassagePage';
import { ImportPassagePage } from './pages/ImportPassagePage';
import { PassageDetailPage } from './pages/PassageDetailPage';
import { VideoLibraryPage } from './pages/VideoLibraryPage';
import { TagPage } from './pages/TagPage';
import { ExamLibraryPage } from './pages/ExamLibraryPage';
import { CreateExamPage } from './pages/CreateExamPage';
import { ExamDetailPage } from './pages/ExamDetailPage';
import { ExamPracticePage } from './pages/ExamPracticePage';
import { VideoEditorPage } from './pages/video-editor/VideoEditorPage';
import { SetupPage } from './pages/SetupPage';
import { SetupGate } from './pages/setup/SetupGate';
import { FOCUS_PAGES, type NavigateFn, type PageKey, type Route, type RouteParams } from './navigation';
import { pushRoute, startHistory, stepRoute, stepTarget, type RouteHistory } from './utils/routeHistory';

/** 前进 / 后退时跳过的页面：整窗练习、剪辑编辑器、练习结果都有自己的进出流程 */
const skipInHistory = (r: Route) => FOCUS_PAGES.has(r.page) || r.page === 'practice-result';

function App() {
  /** 浏览历史（前进 / 后退）；当前页面是 entries[index] */
  const [history, setHistory] = useState<RouteHistory<Route>>(() => startHistory<Route>({ page: 'home' }));
  const route = history.entries[history.index];

  const navigate = useCallback((page: PageKey, params?: RouteParams[PageKey]) => {
    // page 与 params 的配对由 NavigateFn 在调用处保证
    const target = { page, params } as Route;
    if (!needsAi(target)) return setHistory((h) => pushRoute(h, target));
    // 整页靠 AI 的功能：没连 AI 服务时先弹出连接引导，连好后直接进去
    void canOpen(target).then((ok) => (ok ? setHistory((h) => pushRoute(h, target)) : requestAiSetup(target)));
  }, []) as NavigateFn;
  const canBack = stepTarget(history, -1, skipInHistory) !== null;
  const canForward = stepTarget(history, 1, skipInHistory) !== null;
  const back = useCallback(() => setHistory((h) => stepRoute(h, -1, skipInHistory)), []);
  const forward = useCallback(() => setHistory((h) => stepRoute(h, 1, skipInHistory)), []);

  // ⌘[ / ⌘] 与鼠标侧键：后退 / 前进（整窗页面里不响应，它们有自己的退出流程）
  const inFocusPage = FOCUS_PAGES.has(route.page);
  useEffect(() => {
    if (inFocusPage) return;
    // 弹窗打开、正在输入时不响应：跳走会丢掉没保存的内容
    const blocked = (target: EventTarget | null) =>
      Boolean(document.querySelector('[role="dialog"][data-state="open"], [role="alertdialog"][data-state="open"]')) ||
      (target instanceof HTMLElement && Boolean(target.closest('input, textarea, select, [contenteditable="true"]')));
    const onKey = (e: KeyboardEvent) => {
      if (!(e.metaKey || e.ctrlKey) || e.shiftKey || e.altKey || e.repeat || blocked(e.target)) return;
      if (e.key === '[') back();
      else if (e.key === ']') forward();
      else return;
      e.preventDefault();
    };
    const onMouse = (e: MouseEvent) => {
      if (blocked(null)) return;
      if (e.button === 3) back();
      else if (e.button === 4) forward();
    };
    window.addEventListener('keydown', onKey);
    window.addEventListener('mouseup', onMouse);
    return () => {
      window.removeEventListener('keydown', onKey);
      window.removeEventListener('mouseup', onMouse);
    };
  }, [inFocusPage, back, forward]);

  const renderPage = () => {
    switch (route.page) {
      case 'home':
        return <HomePage onNavigate={navigate} />;
      case 'plans':
        return <StudyPlansPage onNavigate={navigate} />;
      case 'plan-detail':
        // 缺少 planId 时回到计划列表（此前会静默打开 id=1 的计划）
        return route.params
          ? <PlanDetailPage key={route.params.planId} planId={route.params.planId} initialTab={route.params.tab} onNavigate={navigate} />
          : <StudyPlansPage onNavigate={navigate} />;
      case 'wordbooks':
        return <WordBookPage onNavigate={navigate} />;
      case 'wordbook-detail':
        return <WordBookDetailPage key={route.params?.id} id={route.params?.id} tab={route.params?.tab} onNavigate={navigate} />;
      case 'word-practice':
        return (
          <WordPracticePage
            // 连着做时从一个日程直接进入另一个日程：换 key 重新初始化（否则停在上一轮的完成状态）
            key={`${route.params?.planId}-${route.params?.scheduleId}-${route.params?.sessionId ?? ''}`}
            planId={route.params?.planId}
            scheduleId={route.params?.scheduleId}
            sessionId={route.params?.sessionId}
            returnTo={route.params?.returnTo}
            onNavigate={navigate}
          />
        );
      case 'practice-result':
        return <PracticeResultPage result={route.params} onNavigate={navigate} />;
      case 'today-summary':
        return <TodaySummaryPage key={`${route.params?.planId}-${route.params?.date ?? ''}`} planId={route.params?.planId} date={route.params?.date} returnTo={route.params?.returnTo} onNavigate={navigate} />;
      case 'word-dictation':
        return <WordDictationPage key={route.params?.bookId} bookId={route.params?.bookId} onNavigate={navigate} />;
      case 'passages':
        return <PassageLibraryPage onNavigate={navigate} />;
      case 'create-passage':
        // 参数变了（如「接着做」上次没做完的）重新挂载，按新的入口初始化
        return <CreatePassagePage key={JSON.stringify(route.params ?? {})} initial={route.params} onNavigate={navigate} />;
      case 'import-passage':
        return <ImportPassagePage onNavigate={navigate} />;
      case 'passage-detail':
        return <PassageDetailPage key={route.params?.passageId} passageId={route.params?.passageId} fromPlan={route.params?.fromPlan} returnTo={route.params?.returnTo} clip={route.params?.clip} tab={route.params?.tab} onNavigate={navigate} />;
      case 'dialogue-practice':
        return route.params ? (
          // key：换素材或换一次练习时重新挂载
          <DialoguePracticePage
            key={`${route.params.kind}-${route.params.refId}-${route.params.dialogueId ?? ''}`}
            kind={route.params.kind}
            refId={route.params.refId}
            dialogueId={route.params.dialogueId}
            summary={route.params.summary}
            onNavigate={navigate}
          />
        ) : null;
      case 'passage-practice':
        return (
          // key：切换题组 / 模式时重新挂载
          <PassagePracticePage
            key={`${route.params?.setId}-${route.params?.mode}-${route.params?.planId ?? ''}-${route.params?.attemptId ?? ''}`}
            setId={route.params?.setId}
            mode={route.params?.mode}
            planId={route.params?.planId}
            attemptId={route.params?.attemptId}
            fromRecords={route.params?.fromRecords}
            returnTo={route.params?.returnTo}
            onNavigate={navigate}
          />
        );
      case 'videos':
        return <VideoLibraryPage key={JSON.stringify(route.params ?? {})} tab={route.params?.tab} videoId={route.params?.videoId} onNavigate={navigate} />;
      case 'video-editor':
        return <VideoEditorPage key={`${route.params?.videoId}:${route.params?.clipId ?? ''}`} videoId={route.params?.videoId} clipId={route.params?.clipId} onNavigate={navigate} />;
      case 'exams':
        return <ExamLibraryPage onNavigate={navigate} />;
      case 'create-exam':
        return (
          <CreateExamPage
            key={`${route.params?.copyFromExamId ?? 'new'}:${route.params?.replanExamId ?? ''}:${route.params?.mode ?? ''}`}
            copyFromExamId={route.params?.copyFromExamId}
            replanExamId={route.params?.replanExamId}
            mode={route.params?.mode}
            onNavigate={navigate}
          />
        );
      case 'exam-detail':
        return route.params
          ? <ExamDetailPage key={route.params.examId} examId={route.params.examId} tab={route.params.tab} onNavigate={navigate} />
          : <ExamLibraryPage onNavigate={navigate} />;
      case 'exam-practice':
        return (
          <ExamPracticePage
            key={`${route.params?.examId ?? ''}:${route.params?.attemptId ?? ''}:${route.params?.planId ?? ''}`}
            examId={route.params?.examId}
            attemptId={route.params?.attemptId}
            planId={route.params?.planId}
            returnTo={route.params?.returnTo}
            onNavigate={navigate}
          />
        );
      case 'tag':
        return <TagPage key={route.params?.tagId} tagId={route.params?.tagId} onNavigate={navigate} />;
      case 'calendar':
        return <CalendarPage onNavigate={navigate} />;
      case 'tutor':
        return <TutorPage key={route.params?.at} initialPrompt={route.params?.prompt} conversationId={route.params?.conversationId} openAt={route.params?.openAt} onNavigate={navigate} />;
      case 'practice-records':
        return <PracticeRecordsPage onNavigate={navigate} />;
      case 'badges':
        return <BadgesPage />;
      case 'jobs':
        // 每次打开（菜单、失败提示的「查看」）重新选页签
        return <JobsPage key={route.params?.at} tab={route.params?.tab} onNavigate={navigate} />;
      case 'settings':
        return <SettingsPage onNavigate={navigate} />;
      case 'setup':
        // 每次从别处打开（清单、就地引导、设置里重新打开）都从那一屏重新开始
        return <SetupPage key={route.params?.step ?? ''} step={route.params?.step} returnTo={route.params?.returnTo} backTo={route.params?.backTo} onNavigate={navigate} />;
      default: {
        const unreachable: never = route;
        return unreachable;
      }
    }
  };

  // 从计划打开的短文：面包屑「计划 › 计划名 › 短文」，侧边栏高亮「计划」
  const fromPlan = route.page === 'passage-detail' ? route.params?.fromPlan : undefined;
  // 视频片段：面包屑「视频库 › 片段」，侧边栏高亮「视频库」
  const fromClips = route.page === 'passage-detail' && route.params?.clip;
  const shellParent = fromPlan
    ? {
        section: 'plans' as const,
        trail: [{ label: fromPlan.planName, onClick: () => navigate('plan-detail', { planId: fromPlan.planId, tab: 'passages' }) }],
      }
    : fromClips
      ? { section: 'videos' as const, trail: [] }
      : undefined;

  return (
    <ErrorBoundary>
      {/* 整窗页面（练习）、启动错误页也不在 AppShell 里：图标提示的容器放在最外层 */}
      <TooltipProvider delayDuration={300}>
      <ToastProvider>
        {/* 自动检查更新与菜单「检查更新…」：在启动错误页也有效，数据库出问题时也能装上修复版 */}
        <UpdateWatcher />
        {/* 数据库打开并升级成功才渲染应用，否则只显示原因（见 StartupGate） */}
        <StartupGate>
          {/* 第一次打开先进设置向导（向导没结束过、也没连上 AI 服务） */}
          <SetupGate onNeedsSetup={() => navigate('setup')}>
          {/* 专注模式页面（单词拼读）自绘整窗框架，其余页面由 AppShell 提供侧边栏与顶栏 */}
          {FOCUS_PAGES.has(route.page) ? (
            renderPage()
          ) : (
            <AppShell page={route.page} onNavigate={navigate} parent={shellParent} activeTagId={route.page === 'tag' ? route.params?.tagId : undefined} history={{ canBack, canForward, onBack: back, onForward: forward }}>
              {renderPage()}
            </AppShell>
          )}
          </SetupGate>
          {/* 新建学习计划（全局弹窗，任何页面都能打开） */}
          <CreatePlanHost onNavigate={navigate} />
          {/* 需要先连接 AI 服务（打开靠 AI 的功能、命令因为没连 AI 失败时） */}
          <NeedsAiSetupHost route={route} onNavigate={navigate} />
          {/* 得到新徽章的庆祝（D88） */}
          <BadgeCelebration page={route.page} onNavigate={navigate} />
          {/* 后台任务：状态同步、任务面板、完成提示、退出确认 */}
          <JobCenter onNavigate={navigate} />
          {/* AI 老师在界面上的动作：打开页面、开始练习、朗读 */}
          <TutorBridge onNavigate={navigate} />
          {/* 局域网里别的设备发来的配对请求（设置 → 附近的设备） */}
          <LanPairRequest />
          {/* 设备互传：发送弹窗（各页面「发送到其他电脑…」）与收到发送时的确认 */}
          <SendToDeviceHost onNavigate={navigate} />
          <LanTransferOffer />
          <DevTools />
        </StartupGate>
      </ToastProvider>
      </TooltipProvider>
    </ErrorBoundary>
  );
}

export default App;
