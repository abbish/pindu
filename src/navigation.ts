/**
 * 页面路由表（唯一 owner）。规范：frontend-code-standard.md §1
 *
 * 新增页面：在 RouteParams 加键 → App.tsx 加 case → 页面文件；tsc 会指出遗漏。
 */
import type { PracticeResult } from './types';
import type { PassageMode } from './types/passage';
import type { DialogueKind } from './types/dialogue';

/** 页面键 → 导航参数 */
export interface RouteParams {
  home: undefined;
  plans: undefined;
  /** tab：打开时选中的页签（从短文练习回来时为 passages） */
  'plan-detail': { planId: number; tab?: 'passages' };
  wordbooks: undefined;
  /** tab：打开时的页签（出词汇理解题的任务点开到「词汇理解」） */
  'wordbook-detail': { id: number; tab?: 'words' | 'vocab' | 'passages' | 'plans' };
  /** returnTo：退出练习回到哪里（默认计划详情） */
  'word-practice': { planId: number; scheduleId: number; sessionId?: string; returnTo?: PassagePracticeReturn };
  /** returnTo：做完今天的练习后回到哪里（默认计划详情） */
  'practice-result': PracticeResult & { returnTo?: PassagePracticeReturn; planName?: string };
  /** 今天的学习总结（D80）：计划今天的最后一项做完后进入 */
  'today-summary': { planId: number; date?: string; returnTo?: PassagePracticeReturn; planName?: string };
  /** 听写（线下）：词汇本的词逐个读三遍，最后看答案核对 */
  'word-dictation': { bookId: number };
  passages: undefined;
  /** 新建短文：可预填来源词汇本 / 计划与必用词 */
  'create-passage': { bookIds?: number[]; planIds?: number[]; wordIds?: number[] } | undefined;
  /** 导入我的材料（粘贴 / 文件 → 原文不改的短文） */
  'import-passage': undefined;
  /** fromPlan：从计划的短文任务打开（面包屑与返回都回到这个计划） */
  /** fromPlan：从计划的短文任务打开；returnTo：读完 / 返回回到哪里（默认这个计划的短文页签） */
  /** clip：视频片段（面包屑与侧边栏在「视频库」下） */
  /** tab：打开时的页签（练习结束回到对应的「阅读理解」/「听力练习」） */
  'passage-detail': { passageId: number; fromPlan?: PlanContext; returnTo?: PassagePracticeReturn; clip?: boolean; tab?: PassageDetailTab };
  /**
   * 按题组练习（阅读 / 听力）。planId：从计划里的短文任务进入（完成后计入计划）；
   * returnTo：练完 / 退出回到哪里（默认短文详情）
   */
  /** attemptId：回看完成的那一次（只读，D86） */
  'passage-practice': { setId: number; mode: PassageMode; planId?: number; attemptId?: number; returnTo?: PassagePracticeReturn; fromRecords?: boolean };
  /**
   * 对话练习（整窗，D92）：用短文 / 场景片段 / 词汇本里的词跟 AI 老师对话。kind + refId：素材；
   * dialogueId：打开这一次练习（接着练或回看），不填先选词再开始
   */
  /** `summary`：从今天的学习总结进来的，退出时回到那里 */
  'dialogue-practice': { kind: DialogueKind; refId: number; dialogueId?: string; summary?: RouteParams['today-summary'] };
  /** 视频库：tab 片段（默认）/ 原始视频；videoId 只看这个视频切出的片段 */
  videos: { tab?: 'clips' | 'sources'; videoId?: number } | undefined;
  /** 剪辑编辑器：预览、调整切分规划（整窗页面） */
  /** clipId：从某个场景片段打开（短文 id）：切到切出它的规划，选中那一段并定位到开头 */
  'video-editor': { videoId: number; clipId?: number };
  /** 试卷库（模拟考试） */
  exams: undefined;
  /**
   * 新建试卷：先选方式——AI 出一份新卷（出卷方向 → AI 规划 → 出题，或照已有试卷的结构）/ 照原卷录入（上传原卷 → 录入 → 核对）。
   * mode：直接进某一种（不显示选择）
   */
  /** 新建试卷；replanExamId：重新规划这份（和新建同一个流程） */
  'create-exam': { copyFromExamId?: number; replanExamId?: number; mode?: CreateExamMode } | undefined;
  /** 试卷详情：tab 打开时的页签 */
  'exam-detail': { examId: number; tab?: ExamDetailTab };
  /**
   * 模拟考试（整窗）。examId：开始 / 接着考；attemptId：打开一次作答（交卷后是成绩报告）；
   * planId：计划里的这场；returnTo：考完回到哪里（默认试卷详情）
   */
  'exam-practice': { examId?: number; attemptId?: number; planId?: number; returnTo?: PassagePracticeReturn };
  /** 标签：这个标签下的全部素材（侧边栏「标签」分组） */
  tag: { tagId: number };
  calendar: undefined;
  /**
   * AI 老师：独立的对话工作台。prompt：从顶栏快速对话进入，开新对话并发出这句；at 区分两次相同的输入；
   * conversationId：打开这个对话（侧边栏「AI 老师」标记的浮层），openAt 区分两次打开同一个
   */
  tutor: { prompt?: string; at?: number; conversationId?: string; openAt?: number } | undefined;
  /** 后台任务：进行中与已结束的全部任务。tab：打开哪个页签（失败提示的「查看」打开「失败」）；at 区分两次打开 */
  jobs: { tab?: JobsTab; at?: number } | undefined;
  /** 题组练习记录（D86） */
  'practice-records': undefined;
  /** 我的徽章（D88） */
  badges: undefined;
  settings: undefined;
  /**
   * 首次使用设置向导（整窗）。不带 step 是从头走一遍，结束后回到 returnTo（没有时回首页）；
   * step：只设这一屏（「完成设置」清单、需要 AI 的入口），设好或跳过后回到 returnTo，它还打不开（没连 AI）时回到 backTo。
   */
  setup: { step?: SetupStep; returnTo?: Route; backTo?: Route } | undefined;
}

export type PageKey = keyof RouteParams;

/** 短文练习结束后回到的页面 */
export type PassagePracticeReturn = 'plan-detail' | 'home' | 'calendar';
/** 短文详情的页签 */
export type PassageDetailTab = 'video' | 'text' | 'words' | 'sets' | 'listening' | 'vocab';

/** 试卷详情的页签 */
export type ExamDetailTab = 'structure' | 'records';

/** 新建试卷的方式：AI 出一份新卷 / 照原卷录入 */
export type CreateExamMode = 'generate' | 'transcribe';

/** 设置向导的各屏 */
export type SetupStep = 'welcome' | 'learner' | 'ai' | 'speech' | 'speak' | 'done';

/** 后台任务页的页签 */
export type JobsTab = 'active' | 'done' | 'failed';

/** 顶部导航中的一级页面 */
export type TopLevelPage = 'home' | 'plans' | 'wordbooks' | 'passages' | 'videos' | 'exams' | 'tag' | 'calendar' | 'tutor' | 'jobs' | 'settings';

/** 从计划进入素材页面时带上的计划（面包屑显示「计划 › 计划名 › …」） */
export interface PlanContext {
  planId: number;
  planName: string;
}

/** 页面使用的导航函数：页面键与参数形状由 RouteParams 约束 */
export type NavigateFn = <K extends PageKey>(page: K, params?: RouteParams[K]) => void;

/** 当前路由（页面键与参数配对） */
export type Route = { [K in PageKey]: { page: K; params?: RouteParams[K] } }[PageKey];

/** 打开一个配好对的路由 */
export const openRoute = (navigate: NavigateFn, route: Route) => (navigate as (page: PageKey, params?: unknown) => void)(route.page, route.params);

/**
 * 专注模式页面：不进 AppShell（侧边栏 + 顶栏），页面自绘整窗框架（如单词拼读）。
 * 其余页面都由 AppShell 包裹，页面只渲染内容区。
 */
export const FOCUS_PAGES: ReadonlySet<PageKey> = new Set<PageKey>(['word-practice', 'practice-result', 'today-summary', 'word-dictation', 'passage-practice', 'video-editor', 'exam-practice', 'dialogue-practice', 'setup']);

/** 页面所属的一级导航（侧边栏高亮） */
export const TOP_LEVEL_OF: Record<PageKey, TopLevelPage> = {
  home: 'home',
  plans: 'plans',
  'plan-detail': 'plans',
  wordbooks: 'wordbooks',
  'wordbook-detail': 'wordbooks',
  'word-practice': 'plans',
  'practice-result': 'plans',
  'today-summary': 'plans',
  'word-dictation': 'wordbooks',
  passages: 'passages',
  'create-passage': 'passages',
  'import-passage': 'passages',
  'passage-detail': 'passages',
  'passage-practice': 'passages',
  'dialogue-practice': 'passages',
  videos: 'videos',
  'video-editor': 'videos',
  exams: 'exams',
  'create-exam': 'exams',
  'exam-detail': 'exams',
  'exam-practice': 'exams',
  tag: 'tag',
  calendar: 'calendar',
  tutor: 'tutor',
  jobs: 'jobs',
  'practice-records': 'home',
  badges: 'home',
  settings: 'settings',
  setup: 'settings',
};

/** 页面默认标题（顶栏面包屑末项） */
export const PAGE_TITLE: Record<PageKey, string> = {
  home: '首页',
  plans: '计划',
  'plan-detail': '计划详情',
  wordbooks: '词汇本',
  'wordbook-detail': '词汇本详情',
  'word-practice': '单词拼读',
  'practice-result': '练习结果',
  'today-summary': '今天的学习',
  'word-dictation': '听写',
  passages: '短文库',
  'create-passage': '新建短文',
  'import-passage': '导入短文',
  'passage-detail': '短文详情',
  'passage-practice': '短文练习',
  'dialogue-practice': '对话练习',
  videos: '视频库',
  'video-editor': '剪辑编辑器',
  exams: '试卷库',
  'create-exam': '新建试卷',
  'exam-detail': '试卷详情',
  'exam-practice': '模拟考试',
  tag: '标签',
  calendar: '学习日历',
  tutor: 'AI 老师',
  jobs: '后台任务',
  'practice-records': '练习记录',
  badges: '我的徽章',
  settings: '设置',
  setup: '设置向导',
};

/** 计划新建、删除等改动后发出：计划列表、首页、日历收到后重新读取 */
export const PLANS_CHANGED_EVENT = 'pindu:plans-changed';
/** 打开「新建学习计划」弹窗（D83：全局弹窗，不是页面；App 里的 CreatePlanHost 接收） */
export const CREATE_PLAN_EVENT = 'pindu:create-plan';
export const openCreatePlan = () => window.dispatchEvent(new Event(CREATE_PLAN_EVENT));
