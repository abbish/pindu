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

/** 一道小题：内容 + 答案；分值取题组的 points */
export interface ItemDraft {
  content: ItemContent;
  answer: ItemAnswer;
  /** 解析（交卷后显示） */
  explanation?: string | null;
}

/** 题组的材料从哪来 */
export type GroupMaterial =
  | { source: 'none' }
  | { source: 'passage'; passageId: Id }
  | { source: 'new_passage'; brief: string }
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
}

/** 试卷状态：draft 还有题组没出题；ready 全部出好，可以考 */
export type ExamStatus = 'draft' | 'ready';

/** 试卷列表项 */
export interface ExamSummary {
  id: Id;
  title: string;
  description: string | null;
  status: ExamStatus;
  examStyle: string | null;
  skills: Skill[];
  sectionCount: number;
  groupCount: number;
  /** 还没出好题的题组数 */
  pendingGroups: number;
  itemCount: number;
  totalScore: number;
  /** 各部分限时之和（秒）；都没限时为 null */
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
}

/** 题组的出题状态 */
export type ExamGroupStatus = 'pending' | 'ready' | 'failed';

/** 已保存的题组：大纲里的题组 + 出题状态 + 小题 */
export interface ExamGroupDetail extends OutlineGroup {
  status: ExamGroupStatus;
  error: string | null;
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
}
