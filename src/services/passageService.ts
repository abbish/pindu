import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { BaseService } from './baseService';
import type { ApiResult, StudyPlanAIResult, Word } from '../types';
import type {
  CreatePlanFromMaterialsRequest,
  PlanMaterialCandidates,
  PlanWordSources,
  WordBookPractice,
  ClipGuide,
  ClipGuideDelta,
  AnalyzeSentenceRequest,
  PassageSceneSuggestRequest,
  SentenceAnalysis,
  AddPassageWordsRequest,
  GeneratePassageRequest,
  GeneratePassagesRequest,
  ImportPassagesRequest, MaterialImportRequest,
  ImportPreview,
  PassageNewWord,
  PassageOrigin,
  PrepareImportRequest,
  GenerateQuestionSetRequest,
  Passage,
  PassageAttempt,
  PassageMode,
  PassageStatistics,
  PassageSummary,
  PassageWordCandidate,
  PassageWordSources,
  PlanScopeCount,
  PlanPassage,
  PlanPassageCandidate,
  PlanPassageCandidatesRequest,
  SuggestTargetWordsRequest,
  TargetWordPick,
  TargetWordSuggestion,
  QuestionSet,
  SetPlanPassagesRequest,
  SubmitPassageAttemptRequest,
  TodayPassageTask,
  PracticeRecordPage,
  PracticeRecordQuery,
  PracticeStats,
  PracticeStatsQuery,
} from '../types/passage';
import type { WordCard } from '../types/material';
import { notifyOnSuccess } from './tagService';

/** 短文库：短文（独立素材）、阅读理解题组、作答与统计 */
class PassageService extends BaseService {
  /** 候选词：按来源（词汇本、学习计划）合并去重 */
  async getWordCandidates(request: PassageWordSources): Promise<ApiResult<PassageWordCandidate[]>> {
    return this.executeWithLoading(() => this.client.invoke<PassageWordCandidate[]>('get_passage_word_candidates', { request }));
  }

  /** 所选计划里每种取词策略能取到的词数 */
  async getPlanScopeCounts(planIds: number[]): Promise<ApiResult<PlanScopeCount[]>> {
    return this.executeWithLoading(() =>
      this.client.invoke<PlanScopeCount[]>('get_plan_scope_counts', {
        planIds,
      }),
    );
  }

  /**
   * 内容规划（后台任务）：AI 提议写几篇、每篇的构思与用词（约 20–40 秒，不保存）。返回任务 id，
   * 规划在 job.result（PassagePlan）；离开页面也会继续，可以停止。`feedback` 为对上一版的调整意见
   */
  async startPlanning(request: GeneratePassageRequest, feedback?: string): Promise<ApiResult<string>> {
    return this.executeWithLoading(() => this.client.invoke<string>('start_passage_planning', { request, feedback: feedback || null }));
  }

  /** 新建短文的场景建议：按所选词汇本的场景与要用的单词给 4–6 个（exclude 已给过的） */
  async suggestScenes(request: PassageSceneSuggestRequest): Promise<ApiResult<string[]>> {
    return this.executeWithLoading(() => this.client.invoke<string[]>('suggest_passage_scenes', { request }));
  }

  /** 按内容规划逐篇写短文（后台任务）：返回任务 id；逐篇状态在 job.detail.items，写好的 id 在 job.result.passageIds */
  async startGeneration(request: GeneratePassagesRequest): Promise<ApiResult<string>> {
    return this.executeWithLoading(() => this.client.invoke<string>('start_passage_generation', { request }));
  }

  async getPassages(filter: { bookId?: number; planId?: number; origin?: PassageOrigin } = {}): Promise<ApiResult<PassageSummary[]>> {
    return this.executeWithLoading(() => this.client.invoke<PassageSummary[]>('get_passages', filter));
  }

  async getPassage(passageId: number): Promise<ApiResult<Passage>> {
    return this.executeWithLoading(() => this.client.invoke<Passage>('get_passage', { passageId }));
  }

  /** 目标词的完整资料（音标、音节、拼读、释义、例句），朗读时点词查看 */
  async getPassageWords(passageId: number): Promise<ApiResult<Word[]>> {
    return this.executeWithLoading(() => this.client.invoke<Word[]>('get_passage_words', { passageId }));
  }

  /** 不在词汇本的目标词已有的单词卡 */
  async getWordCards(passageId: number): Promise<ApiResult<WordCard[]>> {
    return this.executeWithLoading(() => this.client.invoke<WordCard[]>('get_passage_word_cards', { passageId }));
  }

  /** 读原文时把选中的词加成目标词，返回更新后的短文 */
  /** `form`：词组在原文里的写法（句子分析给出的，如 picked it up）；读原文划选时不传 */
  async addTargetWord(passageId: number, word: string, form?: string): Promise<ApiResult<Passage>> {
    return this.executeWithLoading(() => this.client.invoke<Passage>('add_passage_target_word', { passageId, word, form }));
  }

  /** 移除一个目标词，返回更新后的短文 */
  async removeTargetWord(passageId: number, word: string): Promise<ApiResult<Passage>> {
    return this.executeWithLoading(() => this.client.invoke<Passage>('remove_passage_target_word', { passageId, word }));
  }

  /** 重新挑选词汇：AI 按条件从原文里挑一组建议（不保存） */
  async suggestTargetWords(request: SuggestTargetWordsRequest): Promise<ApiResult<TargetWordSuggestion[]>> {
    return this.executeWithLoading(() => this.client.invoke<TargetWordSuggestion[]>('suggest_passage_target_words', { request }));
  }

  /** 把目标词整体换成这组，返回更新后的短文 */
  async setTargetWords(passageId: number, words: TargetWordPick[]): Promise<ApiResult<Passage>> {
    return this.executeWithLoading(() => this.client.invoke<Passage>('set_passage_target_words', { request: { passageId, words } }));
  }

  /** 改标题 / 难度 / 场景描述（不传的不改；场景描述传空字符串为清除），返回更新后的短文 */
  async updateInfo(passageId: number, info: { title?: string; level?: string; scene?: string }): Promise<ApiResult<Passage>> {
    return this.executeWithLoading(() => this.client.invoke<Passage>('update_passage_info', { request: { passageId, ...info } }));
  }

  /** 改一句的中文译文（`index` 从 0 开始），返回更新后的短文 */
  async updateTranslation(passageId: number, index: number, zh: string): Promise<ApiResult<Passage>> {
    return this.executeWithLoading(() => this.client.invoke<Passage>('update_passage_translation', { passageId, index, zh }));
  }

  /** 分析短文里的一句（已分析过且不要求重新分析时直接返回保存的结果） */
  async analyzeSentence(request: AnalyzeSentenceRequest): Promise<ApiResult<SentenceAnalysis>> {
    return this.executeWithLoading(() => this.client.invoke<SentenceAnalysis>('analyze_sentence', { request }));
  }

  /** 场景片段已有的内容讲解（还没生成过为 null） */
  async getClipGuide(passageId: number): Promise<ApiResult<ClipGuide | null>> {
    return this.executeWithLoading(() => this.client.invoke<ClipGuide | null>('get_clip_guide', { passageId }));
  }

  /** 生成场景片段的内容讲解（覆盖已有的）；生成过程中的增量见 onClipGuideDelta */
  async generateClipGuide(passageId: number, requestId: string): Promise<ApiResult<ClipGuide>> {
    return this.executeWithLoading(() => this.client.invoke<ClipGuide>('generate_clip_guide', { passageId, requestId }));
  }

  /** 订阅讲解的流式增量；返回取消订阅函数 */
  onClipGuideDelta(handler: (delta: ClipGuideDelta) => void): Promise<UnlistenFn> {
    return listen<ClipGuideDelta>('clip-guide-delta', (event) => handler(event.payload));
  }

  /** 给还没有单词卡的未收录目标词生成单词卡（后台任务）；都有了返回 null */
  async startWordCards(passageId: number): Promise<ApiResult<string | null>> {
    return this.executeWithLoading(() => this.client.invoke<string | null>('start_word_cards', { passageId }));
  }

  async deletePassage(passageId: number): Promise<ApiResult<void>> {
    return notifyOnSuccess(await this.executeWithLoading(() => this.client.invoke<void>('delete_passage', { passageId })));
  }

  /** 出一套阅读理解题（后台任务）：返回任务 id；完成后题组已保存，job.result 为 { setId, name, count } */
  async startQuestionSetGeneration(request: GenerateQuestionSetRequest): Promise<ApiResult<string>> {
    return this.executeWithLoading(() => this.client.invoke<string>('start_question_set_generation', { request }));
  }

  async getQuestionSet(setId: number): Promise<ApiResult<QuestionSet>> {
    return this.executeWithLoading(() => this.client.invoke<QuestionSet>('get_question_set', { setId }));
  }

  /** 题组改名（同一篇同一方式不能重名），返回改名后的题组 */
  async renameQuestionSet(setId: number, name: string): Promise<ApiResult<QuestionSet>> {
    return this.executeWithLoading(() => this.client.invoke<QuestionSet>('rename_question_set', { setId, name }));
  }

  async deleteQuestionSet(setId: number): Promise<ApiResult<void>> {
    return this.executeWithLoading(() => this.client.invoke<void>('delete_question_set', { setId }));
  }

  /** 开始练习某套题；有未提交的同模式作答时接着用 */
  /** 开始作答；planId：从计划里的短文任务进入（完成后计入计划，待开始的计划随之开始） */
  async startAttempt(setId: number, mode: PassageMode, planId?: number): Promise<ApiResult<PassageAttempt>> {
    return this.executeWithLoading(() =>
      this.client.invoke<PassageAttempt>('start_passage_attempt', {
        setId,
        mode,
        planId,
      }),
    );
  }

  /** 提交作答：客观题即时判分，开放题 AI 评分 */
  async submitAttempt(request: SubmitPassageAttemptRequest): Promise<ApiResult<PassageAttempt>> {
    return this.executeWithLoading(() => this.client.invoke<PassageAttempt>('submit_passage_attempt', { request }));
  }

  /** 开放题评分失败后重试 */
  /** 一次作答（含逐题结果，今天的学习总结用） */
  async getAttempt(attemptId: number): Promise<ApiResult<PassageAttempt>> {
    return this.executeWithLoading(() => this.client.invoke<PassageAttempt>('get_passage_attempt', { attemptId }));
  }

  /** 题组练习记录（短文 / 场景片段 / 词汇本，计划里的与自由练习都在，没做完的在前，D86） */
  async getPracticeRecords(request: PracticeRecordQuery): Promise<ApiResult<PracticeRecordPage>> {
    return this.executeWithLoading(() => this.client.invoke<PracticeRecordPage>('get_practice_records', { request }));
  }

  /** 题组练习统计：次数、成绩、各题组、按题型、常错的词 */
  async getPracticeStats(request: PracticeStatsQuery): Promise<ApiResult<PracticeStats>> {
    return this.executeWithLoading(() => this.client.invoke<PracticeStats>('get_practice_stats', { request }));
  }

  async regradeOpen(attemptId: number): Promise<ApiResult<PassageAttempt>> {
    return this.executeWithLoading(() => this.client.invoke<PassageAttempt>('regrade_passage_open', { attemptId }));
  }

  async getStatistics(planId?: number): Promise<ApiResult<PassageStatistics>> {
    return this.executeWithLoading(() =>
      this.client.invoke<PassageStatistics>('get_passage_statistics', {
        planId,
      }),
    );
  }

  // ==================== 导入材料 ====================

  /** 预处理材料：清理、分句、按篇幅拆好（确定性，不用 AI，不保存） */
  async prepareImport(request: PrepareImportRequest): Promise<ApiResult<ImportPreview>> {
    return this.executeWithLoading(() => this.client.invoke<ImportPreview>('prepare_passage_import', { request }));
  }

  /** 导入几篇材料（后台任务）：返回任务 id；逐篇状态在 job.detail.items，导入好的 id 在 job.result.passageIds */
  async startImport(request: ImportPassagesRequest): Promise<ApiResult<string>> {
    return this.executeWithLoading(() => this.client.invoke<string>('start_passage_import', { request }));
  }

  /** 把 PDF / 图片 / Word 交给 AI 读取（后台任务）；完成后 job.result 是导入预览（ImportPreview） */
  async startMaterialImport(request: MaterialImportRequest): Promise<ApiResult<string>> {
    return this.executeWithLoading(() => this.client.invoke<string>('start_material_import', { request }));
  }

  /** 短文里还不在词汇本的目标词 */
  async getNewWords(passageId: number): Promise<ApiResult<PassageNewWord[]>> {
    return this.executeWithLoading(() => this.client.invoke<PassageNewWord[]>('get_passage_new_words', { passageId }));
  }

  /** 把短文里的生词加进词汇本，返回新建单词的 id */
  async addWordsToBook(request: AddPassageWordsRequest): Promise<ApiResult<number[]>> {
    return this.executeWithLoading(() => this.client.invoke<number[]>('add_passage_words_to_book', { request }));
  }

  // ==================== 学习计划里的短文 ====================

  /** 计划里的短文任务（按顺序，含状态与完成作答） */
  async getPlanPassages(planId: number): Promise<ApiResult<PlanPassage[]>> {
    return this.executeWithLoading(() => this.client.invoke<PlanPassage[]>('get_plan_passages', { planId }));
  }

  /** 修改计划的练习内容、短文（完整顺序）与间隔天数 */
  async setPlanPassages(request: SetPlanPassagesRequest): Promise<ApiResult<void>> {
    return this.executeWithLoading(() => this.client.invoke<void>('set_plan_passages', { request }));
  }

  /** 今天的短文任务（首页） */
  async getTodayPassageTasks(): Promise<ApiResult<TodayPassageTask[]>> {
    return this.executeWithLoading(() => this.client.invoke<TodayPassageTask[]>('get_today_passage_tasks'));
  }

  /** 可加进计划的短文（按相关度排序，含题组） */
  async getPlanPassageCandidates(request: PlanPassageCandidatesRequest): Promise<ApiResult<PlanPassageCandidate[]>> {
    return this.executeWithLoading(() => this.client.invoke<PlanPassageCandidate[]>('get_plan_passage_candidates', { request }));
  }

  /** 新建 / 调整计划时可选的全部素材：词汇本（带词汇理解题组）+ 短文与场景片段（D69） */
  async getPlanMaterialCandidates(request: PlanPassageCandidatesRequest): Promise<ApiResult<PlanMaterialCandidates>> {
    return this.executeWithLoading(() => this.client.invoke<PlanMaterialCandidates>('get_plan_material_candidates', { request }));
  }

  /** 词汇本的题组（D69） */
  async getWordBookPractice(bookId: number): Promise<ApiResult<WordBookPractice>> {
    return this.executeWithLoading(() => this.client.invoke<WordBookPractice>('get_word_book_practice', { bookId }));
  }

  /** 给词汇本出题前准备练习载体，返回它的短文编号（之后照常用 startQuestionSetGeneration） */
  async prepareWordBookPractice(bookId: number): Promise<ApiResult<number>> {
    return this.executeWithLoading(() => this.client.invoke<number>('prepare_word_book_practice', { bookId }));
  }

  /** 预览：所选素材里的词按顺序排出的单词日程（不用 AI） */
  async previewPlanMaterials(
    sources: PlanWordSources,
    opts: { dailyNewWords?: number; planDays?: number; practiceMode?: 'sprint' | 'standard' | 'thorough'; startDate?: string }
  ): Promise<ApiResult<StudyPlanAIResult>> {
    return this.executeWithLoading(() =>
      this.client.invoke<StudyPlanAIResult>('preview_plan_materials', { request: { sources, dailyNewWords: opts.dailyNewWords ?? 0, planDays: opts.planDays, practiceMode: opts.practiceMode, startDate: opts.startDate } })
    );
  }

  /** 从素材新建计划，返回计划编号 */
  async createPlanFromMaterials(request: CreatePlanFromMaterialsRequest): Promise<ApiResult<number>> {
    return this.executeWithLoading(() => this.client.invoke<number>('create_plan_from_materials', { request }));
  }

  /** 重新给计划里在等题的练习出题（出题失败后重试，D71）；返回开始出题的个数 */
  async startPlanQuestionSets(planId: number): Promise<ApiResult<number>> {
    return this.executeWithLoading(() => this.client.invoke<number>('start_plan_question_sets', { planId }));
  }

  /** 只朗读的短文任务：读完了；readMs 是这次朗读的有效时长（在计划列表里直接点的不传） */
  async completePlanPassageReading(planId: number, passageId: number, readMs?: number): Promise<ApiResult<void>> {
    return this.executeWithLoading(() =>
      this.client.invoke<void>('complete_plan_passage_reading', {
        planId,
        passageId,
        readMs: readMs ?? null,
      }),
    );
  }
}

export const passageService = new PassageService();
