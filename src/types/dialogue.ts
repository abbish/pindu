/**
 * 对话练习（handlers/dialogue.rs，D92）：学生用素材里的词跟 AI 老师对话。
 * 对话内容是 pi 的会话（消息与事件格式同 AI 老师对话，见 ./tutor）；练习记录在 `dialogue_sessions`。
 */
import type { PiEvent, PiMessage } from './tutor';

/** 练习素材：passage 短文或场景片段 / word_book 词汇本 / video 原始视频 / exam 试卷 / plan 学习计划（D95） */
export type DialogueKind = 'passage' | 'word_book' | 'video' | 'exam' | 'plan';
/** 玩法：auto 让老师决定 / roleplay 情景对话 / chat 聊聊内容 */
export type DialogueMode = 'auto' | 'roleplay' | 'chat';
/** 学生对一个词的情况：new 没练过 / weak 还没记牢 / trouble 拼写常错 / mastered 已经掌握 */
export type DialogueWordStatus = 'new' | 'weak' | 'trouble' | 'mastered';
/** AI 老师对一次用词的评价 */
export type DialogueVerdict = 'good' | 'awkward' | 'wrong';
/** 纠正卡片的种类 */
export type DialogueCardKind = 'missing_word' | 'word_choice' | 'grammar' | 'better' | 'english';

/** 素材里的一个词（素材的全部词汇都是练习范围；`focus` 是这次优先练的） */
export interface DialogueTarget {
  word: string;
  /** 中文释义（可能为空） */
  meaning: string;
  /** 词组在素材里的写法 */
  forms?: string[];
  status: DialogueWordStatus;
  /** 一句例句（可能没有；只有优先练的带） */
  example?: string;
  /** 这次优先练的（以前的练习没有这个标记：全部算优先练，见 utils/dialogueTranscript.ts 的 focusOf） */
  focus?: boolean;
}

/** 学生用到一个目标词（代码匹配；verdict / note 是 AI 老师的评价） */
export interface DialogueUse {
  word: string;
  /** 学生写下的形式（reserved、picked it up） */
  form: string;
  sentence: string;
  /** 第几句（从 1 开始） */
  index: number;
  at: string;
  verdict?: DialogueVerdict;
  note?: string;
}

/** 学生说的一句 */
export interface DialogueLine {
  index: number;
  text: string;
  at: string;
}

/** 纠正卡片 */
export interface DialogueCard {
  kind: DialogueCardKind;
  /** 针对学生的第几句 */
  index: number;
  /** 学生原话里的那一段 */
  original: string;
  /** 更好的说法 */
  better: string;
  /** 中文说明 */
  note: string;
  /** 涉及的目标词 */
  word?: string;
  at: string;
}

/** 值得记下的词（不是这次的目标词） */
export interface DialogueNewWord {
  word: string;
  meaning: string;
  example: string;
}

export interface DialogueHighlight {
  word: string;
  index: number;
  sentence: string;
  note: string;
}

export interface DialogueRemember {
  say: string;
  note: string;
}

/** 收尾小结：AI 写评价与要记住的，用上 / 没用上的词与句数由代码算 */
export interface DialogueSummary {
  comment: string;
  highlights: DialogueHighlight[];
  remember: DialogueRemember[];
  nextTime: string;
  used: string[];
  usedWell: string[];
  unused: string[];
  sentences: number;
}

/** 一次对话练习 */
export interface DialogueSession {
  id: string;
  kind: DialogueKind;
  refId: number;
  /** 开始时素材的名字 */
  title: string;
  mode: DialogueMode;
  targets: DialogueTarget[];
  uses: DialogueUse[];
  sentences: number;
  lines: DialogueLine[];
  cards: DialogueCard[];
  newWords: DialogueNewWord[];
  summary: DialogueSummary | null;
  activeMs: number;
  /** active 进行中 / completed 已结束（结束通话或 AI 老师收尾；有没有小结看 summary） */
  status: 'active' | 'completed';
  startedAt: string;
  updatedAt: string;
  completedAt: string | null;
}

/** 开始前的准备 */
export interface DialoguePreparation {
  kind: DialogueKind;
  refId: number;
  /** 短文 / 场景片段 / 词汇本 */
  kindLabel: string;
  title: string;
  candidates: DialogueTarget[];
  /** 按学习情况默认挑的词 */
  defaults: string[];
  /** 最近的练习（新的在前） */
  recent: DialogueSession[];
}

export interface StartDialogueRequest {
  kind: DialogueKind;
  refId: number;
  /** 选定的目标词（空 = 按学习情况自动挑） */
  words?: string[];
  mode?: DialogueMode;
}

export interface DialogueSendRequest {
  dialogueId: string;
  message?: string;
  /** hint「提示」/ finish 结束通话后「总结一下」 */
  action?: 'hint' | 'finish';
}

export interface DialogueUiAnswer {
  dialogueId: string;
  requestId: string;
  value?: string;
  cancelled?: boolean;
}

/** 打开一次练习：记录 + pi 的消息 + 现状 */
export interface DialogueOpened {
  session: DialogueSession;
  messages: PiMessage[];
  running: boolean;
  pendingAsks: unknown[];
  seq: number;
  replay: PiEvent[];
}

/** `dialogue-event` 的内容（同 tutor-event，按 dialogueId 区分） */
export interface DialogueEventPayload {
  dialogueId: string;
  seq: number;
  event: PiEvent;
}
