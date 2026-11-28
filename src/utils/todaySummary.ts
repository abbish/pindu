/**
 * 今天的学习总结（D80，纯函数）：把今天几次单词拼读的单词状态合起来算通过与一次答对率（口径同单词拼读结果页），
 * 以及做题回顾里一个答案怎么显示。
 */
import type { WordPracticeState } from '../types/study.ts';
import type { PassageQuestion } from '../types/passage.ts';
import type { DialogueKind } from '../types/dialogue.ts';

export interface WordsSummary {
  total: number;
  passed: number;
  /** 一次答对率（新词三步、复习词只算第三步） */
  stepAccuracy: number;
  passedList: WordPracticeState[];
  difficultList: WordPracticeState[];
  /** 点了「我已掌握」跳过的 */
  skipped: number;
}

/** 同一个词今天练了几次时以最后一次为准（states 按练习先后排） */
export function wordsSummary(states: WordPracticeState[]): WordsSummary {
  const byWord = new Map<number, WordPracticeState>();
  for (const w of states) byWord.set(w.wordId, w);
  const words = [...byWord.values()];
  const passedOf = (w: WordPracticeState) => w.passed && w.reviewCorrect !== false;
  let due = 0;
  let right = 0;
  for (const w of words) {
    const steps = w.isReview ? w.stepResults.slice(2, 3) : w.stepResults.slice(0, 3);
    due += w.isReview ? 1 : 3;
    right += steps.filter(Boolean).length;
  }
  return {
    total: words.length,
    passed: words.filter(passedOf).length,
    stepAccuracy: due > 0 ? (right / due) * 100 : 0,
    passedList: words.filter(passedOf),
    difficultList: words.filter((w) => !passedOf(w)),
    skipped: words.filter((w) => w.known).length,
  };
}

const letter = (i: number) => String.fromCharCode(65 + i);

/** 一道题的答案怎么写：选项题写「B. 选项」，判断题写「正确 / 错误」，其余照原样；没作答写「没有作答」 */
export function answerText(q: Pick<PassageQuestion, 'kind' | 'options'>, value: string | null | undefined): string {
  if (value == null || value === '') return '没有作答';
  if (q.kind === 'true_false') return value === 'true' ? '正确' : value === 'false' ? '错误' : value;
  if (q.options.length > 0 && /^\d+$/.test(value)) {
    const i = Number(value);
    if (i < q.options.length) return `${letter(i)}. ${q.options[i]}`;
  }
  return value;
}

/** 今天学过、可以接着做对话练习的素材 */
export interface DialogueMaterial {
  kind: DialogueKind;
  refId: number;
  /** 菜单里的名字：词汇本《x》/《短文名》 */
  label: string;
}

/**
 * 今天学过的素材（D92）：今天完成的短文 / 场景片段任务（词汇本的词汇练习算词汇本）+ 今天练了单词时计划里的词汇本；去重，短文在前。
 */
export function dialogueMaterials(
  doneTasks: { passageId: number; title: string; wordBookId: number | null }[],
  books: { id: number; title: string }[]
): DialogueMaterial[] {
  const out: DialogueMaterial[] = [];
  const add = (m: DialogueMaterial) => {
    if (!out.some((x) => x.kind === m.kind && x.refId === m.refId)) out.push(m);
  };
  for (const t of doneTasks) {
    if (t.wordBookId) add({ kind: 'word_book', refId: t.wordBookId, label: `词汇本《${t.title}》` });
    else add({ kind: 'passage', refId: t.passageId, label: `《${t.title}》` });
  }
  for (const b of books) add({ kind: 'word_book', refId: b.id, label: `词汇本《${b.title}》` });
  return out;
}
