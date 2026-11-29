/**
 * 试卷（模拟考试）的类型，对应 Rust `types/exam.rs`（camelCase；带原型的对象用 `prototype` 区分）。
 * 程序只固定作答原型；考试的结构与题型由模型按出卷方向给出，写在大纲里。
 */
import type { Id } from './common';
import type { Tag } from './material';

/** 作答原型：选择 / 匹配 / 填空 / 排序 / 书面作答 / 口头作答 */
export type Prototype = 'select' | 'match' | 'fill' | 'order' | 'write' | 'speak';

/** 试卷部分考的技能；language 是语言知识（词汇、语法、完形等） */
export type Skill = 'reading' | 'listening' | 'writing' | 'speaking' | 'language';

/** 口头作答的方式：read_aloud 朗读 / respond 回答 */
export type SpeakMode = 'read_aloud' | 'respond';

/** 匹配题的一个选项 */
export interface BankOption {
  /** 选项编号，如 "A"、"i" */
  key: string;
  text: string;
}

/** 评分标准的一个维度 */
export interface Criterion {
  name: string;
  /** 这一维的满分 */
  max: number;
  /** 各档的说明 */
  descriptors?: string | null;
}

/** 写作 / 口语的评分标准 */
export interface Rubric {
  criteria: Criterion[];
}

/** 题组的参数（一组题共用） */
export type GroupParams =
  | {
      prototype: 'select';
      /** 共用的选项（如 True / False / Not Given）；为空时每题自带选项 */
      options: string[];
      multi: boolean;
      /** 多选按选对的比例给分 */
      partial: boolean;
    }
  | {
      prototype: 'match';
      bank: BankOption[];
      /** 一个选项能否用于多个条目 */
      reuse: boolean;
    }
  | {
      prototype: 'fill';
      /** 版式（Markdown），空位写 `[[n]]`；为空时每题自带一句话 */
      layout: string | null;
      /** 选词池；为空时自己写 */
      bank: string[];
      /** 每空最多几个词 */
      maxWords: number | null;
    }
  | { prototype: 'order'; partial: boolean }
  | { prototype: 'write'; rubric: Rubric; minWords: number | null; maxWords: number | null }
  | {
      prototype: 'speak';
      mode: SpeakMode;
      rubric: Rubric | null;
      /** 准备时间（秒） */
      prepSec: number | null;
      /** 作答时间上限（秒） */
      speakSec: number;
    };

/** 一道小题的内容 */
export type ItemContent =
  | { prototype: 'select'; stem: string; options: string[] }
  | { prototype: 'match'; prompt: string }
  | {
      prototype: 'fill';
      /** 这一空的编号（版式或本题文字里的 `[[n]]`） */
      blank: number;
      /** 题组没有版式时，含这一空的那句话 */
      text: string | null;
    }
  | { prototype: 'order'; segments: string[] }
  | { prototype: 'write'; prompt: string; reference: string | null }
  | { prototype: 'speak'; prompt: string; text: string | null };

/** 标准答案（交卷前不发给作答页） */
export type ItemAnswer =
  | { prototype: 'select'; correct: number[] }
  | { prototype: 'match'; key: string }
  | { prototype: 'fill'; accepted: string[] }
  | { prototype: 'order'; order: number[] }
  | { prototype: 'write' }
  | { prototype: 'speak' };

/** 学习者的作答 */
export type ItemResponse =
  | { prototype: 'select'; chosen: number[] }
  | { prototype: 'match'; key: string }
  | { prototype: 'fill'; text: string }
  | { prototype: 'order'; order: number[] }
  | { prototype: 'write'; text: string }
  | { prototype: 'speak'; file: string | null; transcript: string | null };

/** 原卷上的一块插图：第几页（从 1 开始）+ 页面内的相对方框 [x0, y0, x1, y1]（0–1） */
export interface Figure {
  page: number;
  rect: [number, number, number, number];
}

/** 答案从哪来：原卷的答案 / 原卷没有答案时 AI 做的 / 学习者改过或确认过 */
export type AnswerFrom = 'paper' | 'ai' | 'user';

/** 小题和原卷的对应（照原卷录入的题才有，AI 出的新题都为空） */
export interface ItemSource {
  /** 原题号（如 "5"、"(3)"）；为空时连续编号 */
  label: string | null;
  figure: Figure | null;
  answerFrom: AnswerFrom | null;
  /** 待核对的说明；为空表示不用核对 */
  doubt: string | null;
}

/** 一道小题：内容 + 答案；分值取题组的 points */
export interface ItemDraft {
  content: ItemContent;
  answer: ItemAnswer;
  /** 解析（交卷后显示） */
  explanation?: string | null;
  /** 和原卷的对应；改题时不传原题号与插图就保留原来的，答案来源由程序记 */
  source?: ItemSource;
}

/** 题组的材料从哪来 */
export type GroupMaterial =
  | { source: 'none' }
  | { source: 'passage'; passageId: Id }
  | { source: 'new_passage'; brief: string; key?: string | null }
  | { source: 'word_book'; bookId: Id };

/** 大纲里的一个题组 */
export interface OutlineGroup {
  /** 已保存的题组的编号；新的为 null */
  id?: Id | null;
  /** 题型名称（考试里的叫法） */
  typeName: string;
  /** 给学习者的作答说明 */
  instructions: string;
  params: GroupParams;
  /** 几道小题（填空是几空） */
  count: number;
  /** 每题几分 */
  points: number;
  material: GroupMaterial;
  /** 给出题的要求 */
  brief: string | null;
  /** 听力材料最多播放几遍 */
  plays: number | null;
  /** 复制自哪个已有题组 */
  sourceSetId: Id | null;
}

/** 一部分原始分的换算：按比例换成 0–max，或按得分率查表 */
export type SectionConversion =
  | { kind: 'linear'; max: number }
  | { kind: 'table'; steps: ScaleStep[] };

/** 换算表的一档：得分率（0–1）达到 min 就是 value */
export interface ScaleStep {
  min: number;
  value: number;
}

/** 大纲里的一个部分 */
export interface OutlineSection {
  /** 已保存的部分的编号；新的为 null */
  id?: Id | null;
  skill: Skill;
  title: string;
  instructions: string | null;
  /** 限时（秒）；为空不限时 */
  timeLimitSec: number | null;
  conversion: SectionConversion | null;
  groups: OutlineGroup[];
}

/** 整卷参考分怎么得出 */
export type ScaleAggregate =
  | { kind: 'sum' }
  | { kind: 'average'; roundTo: number | null }
  | { kind: 'linear'; max: number };

/** 参考分的算法（来自模型对这场考试的理解） */
export interface ExamScale {
  /** 分数的名字，如「雅思总分」 */
  label: string;
  aggregate: ScaleAggregate;
}

/** 试卷大纲 */
export interface ExamOutline {
  sections: OutlineSection[];
  scale: ExamScale | null;
}

/** 换算后的参考分 */
export interface ReportedScore {
  label: string;
  value: number;
  max: number | null;
  /** 各部分换算后的分数（没有换算的为 null） */
  sections: (number | null)[];
}

/** 原型的中文名 */
export const PROTOTYPE_LABEL: Record<Prototype, string> = {
  select: '选择',
  match: '匹配',
  fill: '填空',
  order: '排序',
  write: '书面作答',
  speak: '口头作答',
};

/** 技能的中文名 */
export const SKILL_LABEL: Record<Skill, string> = {
  reading: '阅读',
  listening: '听力',
  writing: '写作',
  speaking: '口语',
  language: '语言知识',
};

// ==================== 试卷（存储与命令） ====================

/** 出卷方向：每一项都是提示词里的一个变量 */
export interface ExamDirection {
  /** 参照的考试（自由文字，如「雅思学术类」）；为空按水平与要求设计 */
  examStyle: string | null;
  skills: Skill[];
  /** 难度（自由文字） */
  difficulty: string | null;
  topic: string | null;
  /** 其它要求（时长、题量、侧重点……） */
  requirements: string | null;
  /** 样卷分析出的结构描述 */
  sample: string | null;
  /** 学习者选的素材（规划时优先用来出对应的部分） */
  materials: DirectionMaterial[];
}

/** 出卷方向里选的一份素材：passage（短文或场景片段）/ word_book（词汇本） */
export interface DirectionMaterial {
  kind: 'passage' | 'word_book';
  id: Id;
}

/** 试卷状态：draft 还有题组没出题；ready 全部出好，可以考 */
export type ExamStatus = 'draft' | 'ready';

/** 试卷列表项 */
/** 试卷从哪来：AI 出的新卷 / 照原卷录入 */
export type ExamOrigin = 'generated' | 'transcribed';

export interface ExamSummary {
  id: Id;
  title: string;
  description: string | null;
  status: ExamStatus;
  origin: ExamOrigin;
  examStyle: string | null;
  skills: Skill[];
  sectionCount: number;
  groupCount: number;
  /** 还没出好题的题组数 */
  pendingGroups: number;
  itemCount: number;
  totalScore: number;
  /** 考试时长（秒）：整张卷子一个倒计时；为 null 不限时 */
  timeLimitSec: number | null;
  tags: Tag[];
  createdAt: string;
  updatedAt: string;
}

/** 一道已保存的小题 */
export interface ExamItem {
  id: Id;
  content: ItemContent;
  answer: ItemAnswer;
  explanation: string | null;
  /** 和原卷的对应（照原卷录入） */
  source: ItemSource;
}

/** 题组的出题状态 */
export type ExamGroupStatus = 'pending' | 'ready' | 'failed';

/** 已保存的题组：大纲里的题组 + 出题状态 + 小题 */
export interface ExamGroupDetail extends OutlineGroup {
  status: ExamGroupStatus;
  error: string | null;
  /** 照原卷录入：这组在原卷的第几页 */
  pages: number[];
  /** 照原卷录入：这组的插图 */
  figures: Figure[];
  items: ExamItem[];
}

/** 已保存的部分 */
export interface ExamSectionDetail {
  id: Id;
  skill: Skill;
  title: string;
  instructions: string | null;
  timeLimitSec: number | null;
  conversion: SectionConversion | null;
  groups: ExamGroupDetail[];
}

/** 试卷详情（含答案） */
export interface ExamDetail extends ExamSummary {
  direction: ExamDirection;
  /** 模型对这场考试的理解（Markdown） */
  understanding: string | null;
  scale: ExamScale | null;
  modelName: string | null;
  /** 照原卷录入的说明（没录的部分、整体拿不准的地方） */
  sourceNote: string | null;
  /** 原卷有几页；不是录入的为空 */
  sourcePages: number | null;
  sections: ExamSectionDetail[];
}

/** 一种作答原型的说明与示例 */
export interface PrototypeInfo {
  prototype: Prototype;
  label: string;
  description: string;
  /** 代码能否判分 */
  objective: boolean;
  paramsExample: GroupParams;
  itemExample: ItemDraft;
}

export interface CreateExamRequest {
  /** 为空时按参照的考试起名 */
  title?: string | null;
  direction: ExamDirection;
  /** 照这份试卷的结构（不复制题目） */
  copyFromExamId?: Id | null;
}

export interface UpdateExamDirectionRequest {
  examId: Id;
  direction: ExamDirection;
}

export interface UpdateExamInfoRequest {
  examId: Id;
  title: string;
  description?: string | null;
  /** 考试时长（秒）：不传不改，0 不限时 */
  timeLimitSec?: number | null;
}

export interface SaveExamOutlineRequest {
  examId: Id;
  outline: ExamOutline;
}

export interface AddExamQuestionSetRequest {
  examId: Id;
  setId: Id;
  /** 放进哪个部分；为空按题组的练习方式新建一个部分 */
  sectionId?: Id | null;
}

export interface UpdateExamItemRequest {
  itemId: Id;
  item: ItemDraft;
  /** 照原卷录入：对照原卷改好了（清掉待核对，AI 给的答案记为确认过） */
  resolved?: boolean;
  /** 去掉这道题的插图 */
  clearFigure?: boolean;
}

/** 改一个题组（不动题目）：题型名称、作答说明、每题分值；照原卷录入的题组还可以补听力原文、改插图 */
export interface UpdateExamGroupRequest {
  groupId: Id;
  typeName: string;
  instructions: string;
  points: number;
  /** 听力原文（整段文字）；为空不改 */
  script?: string | null;
  /** 这组的插图；为空不改 */
  figures?: Figure[] | null;
  /** 这组的参数（填空的版式与词库、共用选项、配对的选项列）；为空不改，作答原型不能换 */
  params?: GroupParams | null;
}

/** 改一部分的标题与说明（不动题组；计时按整张卷子的考试时长） */
export interface UpdateExamSectionRequest {
  sectionId: Id;
  title: string;
  /** 这一部分的总说明；为空就不显示 */
  instructions?: string | null;
}

// ==================== 模拟考试（作答） ====================

/** 作答页用的材料：短文的逐句英文（阅读题显示，听力题朗读） */
export interface PaperPassage {
  id: Id;
  title: string;
  sentences: string[];
  /** 视频切出的场景片段 */
  isClip: boolean;
}

/** 作答页的一道题（不含答案） */
export interface PaperItem {
  id: Id;
  content: ItemContent;
  /** 原题号；为空时连续编号 */
  label: string | null;
  figure: Figure | null;
}

/** 作答页的一组题 */
export interface PaperGroup {
  id: Id;
  typeName: string;
  instructions: string;
  params: GroupParams;
  points: number;
  /** 听力材料最多播放几遍 */
  plays: number | null;
  passage: PaperPassage | null;
  /** 这组的插图（照原卷录入） */
  figures: Figure[];
  items: PaperItem[];
}

/** 作答页的一个部分 */
export interface PaperSection {
  id: Id;
  skill: Skill;
  title: string;
  instructions: string | null;
  timeLimitSec: number | null;
  score: number;
  groups: PaperGroup[];
}

/** 作答页拿到的试卷（不含答案） */
export interface ExamPaper {
  examId: Id;
  title: string;
  examStyle: string | null;
  totalScore: number;
  /** 考试时长（秒）；为 null 不限时 */
  timeLimitSec: number | null;
  sections: PaperSection[];
}

/** 一个维度的得分 */
export interface CriterionScore {
  name: string;
  score: number;
  max: number;
}

/** 主观题的评语 */
export interface ResponseFeedback {
  criteria: CriterionScore[];
  comment: string | null;
  /** 改进示例 */
  suggestion: string | null;
  /** 口语：转写出来的文字 */
  transcript: string | null;
  /** 朗读：本机发音评估的分数（0–100） */
  pronunciation: number | null;
}

/** 一道题的作答与得分（交卷前没有分数） */
export interface ExamResponseView {
  itemId: Id;
  response: ItemResponse;
  score: number | null;
  maxScore: number | null;
  feedback: ResponseFeedback | null;
}

/** 一个部分的成绩 */
export interface SectionScore {
  sectionId: Id;
  title: string;
  skill: Skill;
  raw: number;
  full: number;
  /** 换算后的分数（这一部分有换算时） */
  converted: number | null;
}

/** 作答状态：in_progress 作答中 / submitted 已交卷、主观题评分中 / graded 成绩已出 */
export type ExamAttemptStatus = 'in_progress' | 'submitted' | 'graded';

/** 一次作答（列表、对比用） */
export interface ExamAttemptBrief {
  id: Id;
  examId: Id;
  planId: Id | null;
  status: ExamAttemptStatus;
  score: number | null;
  total: number | null;
  reported: ReportedScore | null;
  sections: SectionScore[];
  startedAt: string;
  submittedAt: string | null;
  gradedAt: string | null;
}

/** 一道题的标准答案（交卷后才有） */
export interface ExamAnswerView {
  itemId: Id;
  answer: ItemAnswer;
  explanation: string | null;
  /** 书面作答的参考范文 */
  reference: string | null;
}

/** 一次作答的全部内容 */
export interface ExamAttempt extends ExamAttemptBrief {
  /** 各部分已用时间（部分编号 → 毫秒） */
  sectionElapsed: Record<string, number>;
  /** 听力材料已经播了几遍（材料的短文编号 → 遍数），随作答存库 */
  listenPlays: Record<number, number>;
  currentSection: Id | null;
  gradingError: string | null;
  responses: ExamResponseView[];
  answers: ExamAnswerView[];
}

/** 一道题的作答；response 为 null 表示清掉 */
export interface ResponseInput {
  itemId: Id;
  response: ItemResponse | null;
}

export interface SaveExamResponsesRequest {
  attemptId: Id;
  responses: ResponseInput[];
  sectionElapsed: Record<string, number>;
  /** 听力材料已经播了几遍（短文编号 → 遍数）；后端只收这份卷子的听力材料，只增不减，不超过播放上限 */
  listenPlays: Record<number, number>;
  currentSection: Id | null;
}

// ==================== 计划里的模拟考试 ====================

/** 计划里一场模拟考试的状态：completed 已考 / due 今天 / overdue 过了日期还没考 / upcoming 以后 */
export type PlanExamStatus = 'completed' | 'due' | 'overdue' | 'upcoming';

/** 计划里的一场模拟考试 */
export interface PlanExamTask {
  id: Id;
  planId: Id;
  planName: string;
  /** 计划状态（Active 等；暂停 / 结束时不能考） */
  planStatus: string;
  examId: Id;
  title: string;
  /** 试卷是否出好题（draft 时还不能考） */
  examStatus: ExamStatus;
  scheduledDate: string;
  status: PlanExamStatus;
  attemptId: Id | null;
  completedAt: string | null;
}

export interface AddExamToPlanRequest {
  planId: Id;
  examId: Id;
  /** 本地日期 YYYY-MM-DD */
  scheduledDate: string;
}

// ==================== AI 规划、出题、样卷 ====================

export interface StartExamPlanningRequest {
  examId: Id;
  /** 看过「它的理解」后的修改意见 */
  feedback?: string | null;
}

export interface StartExamGenerationRequest {
  examId: Id;
  /** 只出这几组；为空出全部还没出好的 */
  groupIds?: Id[];
}

export interface StartExamAnalysisRequest {
  examId: Id;
  /** 样卷文件路径（PDF、图片、Word） */
  files: string[];
}

/** 照原卷录入：没有 examId 时新建一份录入的试卷并录全部；有 examId + groupIds 时重录这几组 */
export interface StartExamTranscriptionRequest {
  /** 原卷文件路径（PDF、图片、Word）；重录时不用 */
  files?: string[];
  /** 试卷名称；为空用原卷上的 */
  title?: string | null;
  /** 给 AI 的说明（如「答案在最后一页」） */
  note?: string | null;
  examId?: Id | null;
  groupIds?: Id[];
  /** 重录时的说明（如「第 5 题的选项抄错了」） */
  groupNote?: string | null;
}

/** 原卷的一页 */
export interface ExamSourcePage {
  n: number;
  /** 本机图片地址；服务没启动或文件没了为空 */
  url: string | null;
  /** 来自哪个上传的文件 */
  origin: string;
  /** PDF 的第几页 */
  originPage: number | null;
}

/** 照原卷录入的原卷：每页的图与录入说明 */
export interface ExamSource {
  examId: Id;
  pages: ExamSourcePage[];
  note: string | null;
}

/** 样卷的分析结果（job.result） */
export interface ExamSampleAnalysis {
  structure: string;
  examStyle: string | null;
  skills: Skill[];
}

export interface SaveExamRecordingRequest {
  attemptId: Id;
  itemId: Id;
  /** 16kHz 单声道 16 位 PCM 的 base64 */
  audio: string;
}
