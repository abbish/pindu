import { BaseService } from './baseService';
import { notifyOnSuccess } from './tagService';
import type { ApiResult, LoadingState } from '../types';
import type {
  AddExamQuestionSetRequest,
  CreateExamRequest,
  ExamDetail,
  ExamSummary,
  PrototypeInfo,
  SaveExamOutlineRequest,
  UpdateExamDirectionRequest,
  UpdateExamInfoRequest,
  UpdateExamItemRequest,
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

  /** 删一组题（部分里没题了连同部分删掉） */
  async deleteGroup(groupId: number): Promise<ApiResult<ExamDetail>> {
    return this.executeWithLoading(() => this.client.invoke<ExamDetail>('delete_exam_group', { groupId }));
  }

  /** 删除试卷（连同作答记录；标签数量随之变化） */
  async deleteExam(examId: number): Promise<ApiResult<void>> {
    return notifyOnSuccess(await this.executeWithLoading(() => this.client.invoke<void>('delete_exam', { examId })));
  }
}

export const examService = new ExamService();
