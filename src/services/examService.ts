import { BaseService } from './baseService';
import { notifyOnSuccess } from './tagService';
import type { ApiResult, LoadingState } from '../types';
import type {
  AddExamQuestionSetRequest,
  AddExamToPlanRequest,
  CreateExamRequest,
  ExamAttempt,
  ExamAttemptBrief,
  ExamDetail,
  ExamPaper,
  ExamSource,
  ExamSummary,
  PlanExamTask,
  PrototypeInfo,
  SaveExamOutlineRequest,
  SaveExamRecordingRequest,
  SaveExamResponsesRequest,
  StartExamAnalysisRequest,
  StartExamGenerationRequest,
  StartExamPlanningRequest,
  StartExamTranscriptionRequest,
  UpdateExamDirectionRequest,
  UpdateExamGroupRequest,
  UpdateExamInfoRequest,
  UpdateExamItemRequest,
  UpdateExamSectionRequest,
} from '../types/exam';

/** 试卷库（模拟考试）：新建、出卷方向、大纲、复制已有题组、改题、删除 */
class ExamService extends BaseService {
  /** 作答原型的说明与示例 */
  async getPrototypes(): Promise<ApiResult<PrototypeInfo[]>> {
    return this.executeWithLoading(() => this.client.invoke<PrototypeInfo[]>('get_exam_prototypes'));
  }

  /** 全部试卷（最近改过的在前） */
  async getExams(setLoading?: (state: LoadingState) => void): Promise<ApiResult<ExamSummary[]>> {
    return this.executeWithLoading(() => this.client.invoke<ExamSummary[]>('get_exams'), setLoading);
  }

  /** 试卷详情（含答案） */
  async getExam(examId: number, setLoading?: (state: LoadingState) => void): Promise<ApiResult<ExamDetail>> {
    return this.executeWithLoading(() => this.client.invoke<ExamDetail>('get_exam', { examId }), setLoading);
  }

  /** 新建试卷（草稿） */
  async createExam(request: CreateExamRequest): Promise<ApiResult<ExamDetail>> {
    return this.executeWithLoading(() => this.client.invoke<ExamDetail>('create_exam', { request }));
  }

  /** 改出卷方向 */
  async updateDirection(request: UpdateExamDirectionRequest): Promise<ApiResult<ExamDetail>> {
    return this.executeWithLoading(() => this.client.invoke<ExamDetail>('update_exam_direction', { request }));
  }

  /** 改名称与说明 */
  async updateInfo(request: UpdateExamInfoRequest): Promise<ApiResult<ExamDetail>> {
    return this.executeWithLoading(() => this.client.invoke<ExamDetail>('update_exam_info', { request }));
  }

  /** 整体替换大纲（题目没受影响的题组保留题目） */
  async saveOutline(request: SaveExamOutlineRequest): Promise<ApiResult<ExamDetail>> {
    return this.executeWithLoading(() => this.client.invoke<ExamDetail>('save_exam_outline', { request }));
  }

  /** 复制一套已有题组进试卷 */
  async addQuestionSet(request: AddExamQuestionSetRequest): Promise<ApiResult<ExamDetail>> {
    return this.executeWithLoading(() => this.client.invoke<ExamDetail>('add_exam_question_set', { request }));
  }

  /** 改一道题 */
  async updateItem(request: UpdateExamItemRequest): Promise<ApiResult<ExamDetail>> {
    return this.executeWithLoading(() => this.client.invoke<ExamDetail>('update_exam_item', { request }));
  }

  /** 照原卷录入：这几道题核对过了 */
  async resolveItems(itemIds: number[]): Promise<ApiResult<ExamDetail>> {
    return this.executeWithLoading(() => this.client.invoke<ExamDetail>('resolve_exam_items', { itemIds }));
  }

  /** 改一个题组（名称、作答说明、分值；听力原文、插图） */
  async updateGroup(request: UpdateExamGroupRequest): Promise<ApiResult<ExamDetail>> {
    return this.executeWithLoading(() => this.client.invoke<ExamDetail>('update_exam_group', { request }));
  }

  /** 改一部分的标题、说明与限时 */
  async updateSection(request: UpdateExamSectionRequest): Promise<ApiResult<ExamDetail>> {
    return this.executeWithLoading(() => this.client.invoke<ExamDetail>('update_exam_section', { request }));
  }

  /** 删一组题（部分里没题了连同部分删掉） */
  async deleteGroup(groupId: number): Promise<ApiResult<ExamDetail>> {
    return this.executeWithLoading(() => this.client.invoke<ExamDetail>('delete_exam_group', { groupId }));
  }

  /** 删除试卷（连同作答记录；标签数量随之变化） */
  async deleteExam(examId: number): Promise<ApiResult<void>> {
    return notifyOnSuccess(await this.executeWithLoading(() => this.client.invoke<void>('delete_exam', { examId })));
  }

  // ---------- AI 规划、出题、样卷（后台任务，返回任务 id） ----------

  /** AI 规划结构：写出「它的理解」与大纲（整体替换结构）；带 feedback 时按意见改上一版 */
  async startPlanning(request: StartExamPlanningRequest): Promise<ApiResult<string>> {
    return this.executeWithLoading(() => this.client.invoke<string>('start_exam_planning', { request }));
  }

  /** 出题：先写缺的材料（存进短文库），再逐组出题 */
  async startGeneration(request: StartExamGenerationRequest): Promise<ApiResult<string>> {
    return this.executeWithLoading(() => this.client.invoke<string>('start_exam_generation', { request }));
  }

  /** 分析样卷：结构写进出卷方向；job.result 是 ExamSampleAnalysis */
  async startAnalysis(request: StartExamAnalysisRequest): Promise<ApiResult<string>> {
    return this.executeWithLoading(() => this.client.invoke<string>('start_exam_analysis', { request }));
  }

  // ---------- 照原卷录入（D91） ----------

  /** 照原卷录入：没有 examId 时新建一份录入的试卷并录全部（试卷编号在任务的 link 里）；有 examId + groupIds 时重录这几组 */
  async startTranscription(request: StartExamTranscriptionRequest): Promise<ApiResult<string>> {
    return this.executeWithLoading(() => this.client.invoke<string>('start_exam_transcription', { request }));
  }

  /** 照原卷录入的原卷：每页图片的地址与录入说明（AI 出的卷没有页面） */
  async getSource(examId: number): Promise<ApiResult<ExamSource>> {
    return this.executeWithLoading(() => this.client.invoke<ExamSource>('get_exam_source', { examId }));
  }

  // ---------- 模拟考试 ----------

  /** 作答页的试卷（不含答案）；还有题组没出好题时失败 */
  async getPaper(examId: number): Promise<ApiResult<ExamPaper>> {
    return this.executeWithLoading(() => this.client.invoke<ExamPaper>('get_exam_paper', { examId }));
  }

  /** 开始考试（有没交卷的就接着考）；planId：计划里的这场 */
  async startAttempt(examId: number, planId?: number | null): Promise<ApiResult<ExamAttempt>> {
    return this.executeWithLoading(() => this.client.invoke<ExamAttempt>('start_exam_attempt', { examId, planId: planId ?? null }));
  }

  /** 保存作答与各部分用时 */
  async saveResponses(request: SaveExamResponsesRequest): Promise<ApiResult<void>> {
    return this.executeWithLoading(() => this.client.invoke<void>('save_exam_responses', { request }));
  }

  /** 交卷：客观题当场判分；有写作 / 口语时 status 为 submitted，后台评分完成后变 graded */
  async submitAttempt(attemptId: number): Promise<ApiResult<ExamAttempt>> {
    return this.executeWithLoading(() => this.client.invoke<ExamAttempt>('submit_exam_attempt', { attemptId }));
  }

  /** 重新评分（写作 / 口语），返回任务 id */
  async regradeAttempt(attemptId: number): Promise<ApiResult<string>> {
    return this.executeWithLoading(() => this.client.invoke<string>('regrade_exam_attempt', { attemptId }));
  }

  /** 一次作答（交卷后带答案、得分与评语） */
  async getAttempt(attemptId: number): Promise<ApiResult<ExamAttempt>> {
    return this.executeWithLoading(() => this.client.invoke<ExamAttempt>('get_exam_attempt', { attemptId }));
  }

  /** 一份试卷的全部作答（最早的在前） */
  async getAttempts(examId: number): Promise<ApiResult<ExamAttemptBrief[]>> {
    return this.executeWithLoading(() => this.client.invoke<ExamAttemptBrief[]>('get_exam_attempts', { examId }));
  }

  /** 放弃一次没交卷的作答 */
  async discardAttempt(attemptId: number): Promise<ApiResult<void>> {
    return this.executeWithLoading(() => this.client.invoke<void>('discard_exam_attempt', { attemptId }));
  }

  /** 删除一次作答（含成绩与录音） */
  async deleteAttempt(attemptId: number): Promise<ApiResult<void>> {
    return this.executeWithLoading(() => this.client.invoke<void>('delete_exam_attempt', { attemptId }));
  }

  /** 保存一道口头作答的录音，返回文件名 */
  async saveRecording(request: SaveExamRecordingRequest): Promise<ApiResult<string>> {
    return this.executeWithLoading(() => this.client.invoke<string>('save_exam_recording', { request }));
  }

  /** 读一道题的录音（WAV 的 base64） */
  async getRecording(attemptId: number, itemId: number): Promise<ApiResult<string>> {
    return this.executeWithLoading(() => this.client.invoke<string>('get_exam_recording', { attemptId, itemId }));
  }

  // ---------- 计划里的模拟考试 ----------

  async getPlanExams(planId: number): Promise<ApiResult<PlanExamTask[]>> {
    return this.executeWithLoading(() => this.client.invoke<PlanExamTask[]>('get_plan_exams', { planId }));
  }

  async getExamPlans(examId: number): Promise<ApiResult<PlanExamTask[]>> {
    return this.executeWithLoading(() => this.client.invoke<PlanExamTask[]>('get_exam_plans', { examId }));
  }

  /** 今天该考的（含过了日期还没考的） */
  async getTodayExamTasks(): Promise<ApiResult<PlanExamTask[]>> {
    return this.executeWithLoading(() => this.client.invoke<PlanExamTask[]>('get_today_exam_tasks'));
  }

  /** 把试卷排进计划的某一天（已在计划里的改日期） */
  async addToPlan(request: AddExamToPlanRequest): Promise<ApiResult<PlanExamTask[]>> {
    return this.executeWithLoading(() => this.client.invoke<PlanExamTask[]>('add_exam_to_plan', { request }));
  }

  async removeFromPlan(planId: number, examId: number): Promise<ApiResult<PlanExamTask[]>> {
    return this.executeWithLoading(() => this.client.invoke<PlanExamTask[]>('remove_exam_from_plan', { planId, examId }));
  }
}

export const examService = new ExamService();
