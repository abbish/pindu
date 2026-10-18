/**
 * 练习任务队列（「看-说-盖-写-查」的出题顺序，纯逻辑）。
 *
 * - 每组 GROUP_SIZE 个词，按步骤交错：组内所有词做完第一步，再轮流做第二步、第三步——
 *   同一个词的两次练习之间隔着其他词，后面的“盖-写”才是从记忆里提取。
 * - 答错并纠正后，同一步在 RETRY_GAP 个任务之后重考（不晚于这个词的下一步），每步最多重考 MAX_RETRIES 次。
 * - 所有组结束后是“当轮小测”：每个词再听写一遍。
 * - 中途恢复：按每个词已做过的步骤跳过。
 * - 复习词（自适应间隔复习安排的到期词）只考第三步：不看答案独立拼写，检验长期记忆；不参加当轮小测。
 * - 快速走法（标准 / 突击练法，D70）：新词先只排第一步；第一步一次写对就过（后两步记为免做），写错才补上第二、三步；
 *   当轮小测只考这次写错过的词（练到最后再追加）。标准练法里早期的复习词改为认读（看英文选中文意思）。
 */
export type PracticeStepNo = 1 | 2 | 3;
export type TaskKind = 'learn' | 'retry' | 'review' | 'recognize';

export interface PracticeTask {
  /** 队列内唯一 */
  id: string;
  /** 在会话单词列表中的下标 */
  wordIndex: number;
  /** 对应后端记录的步骤（小测按第三步记录，成绩只取每步第一次作答） */
  step: PracticeStepNo;
  kind: TaskKind;
  /** 所在组（从 0 开始）；小测为 -1 */
  group: number;
}

export interface QueueWord {
  /** 下一个要做的步骤；4 表示三步都做过 */
  nextStep: 1 | 2 | 3 | 4;
  /** 复习词：只做第三步 */
  reviewOnly?: boolean;
  /** 恢复会话：当轮小测已做过 */
  reviewDone?: boolean;
  /** 恢复会话：答错后还没重考的步骤（放在最前面先补上） */
  pendingRetrySteps?: PracticeStepNo[];
  /** 复习词用认读（D70） */
  recognize?: boolean;
  /** 熟词：不出题（D70） */
  known?: boolean;
}

export const GROUP_SIZE = 5;
export const RETRY_GAP = 3;
export const MAX_RETRIES = 2;

let seq = 0;
const taskId = (kind: TaskKind, wordIndex: number, step: number) => `${kind}-${wordIndex}-${step}-${++seq}`;

export function buildQueue(
  words: QueueWord[],
  { groupSize = GROUP_SIZE, includeReview = true, quick = false }: { groupSize?: number; includeReview?: boolean; quick?: boolean } = {}
): PracticeTask[] {
  const pending = words.map((w, i) => ({ ...w, i })).filter(w => w.nextStep <= 3 && !w.known);
  const tasks: PracticeTask[] = [];
  // 恢复会话：上次答错还没来得及重考的，先补上
  words.forEach((w, i) => {
    for (const step of w.pendingRetrySteps ?? []) {
      tasks.push({ id: taskId('retry', i, step), wordIndex: i, step, kind: 'retry', group: 0 });
    }
  });
  // 分组按单词在会话中的原始位置（恢复时组号不变、做了一半的组保持原样）
  const groupCount = Math.ceil(words.length / groupSize);
  for (let g = 0; g < groupCount; g++) {
    const group = pending.filter(w => Math.floor(w.i / groupSize) === g);
    for (const step of [1, 2, 3] as PracticeStepNo[]) {
      for (const w of group) {
        if (w.reviewOnly && step !== 3) continue;
        // 快速走法：还没做第一步的新词先只排第一步（写错了再补后两步）
        if (quick && !w.reviewOnly && w.nextStep === 1 && step > 1) continue;
        if (w.nextStep > step) continue;
        const kind: TaskKind = w.reviewOnly && w.recognize ? 'recognize' : 'learn';
        tasks.push({ id: taskId(kind, w.i, step), wordIndex: w.i, step, kind, group: g });
      }
    }
  }
  if (includeReview && !quick && words.length > 0) {
    words.forEach((w, i) => {
      if (!w.reviewDone && !w.reviewOnly && !w.known) tasks.push({ id: taskId('review', i, 3), wordIndex: i, step: 3, kind: 'review', group: -1 });
    });
  }
  return tasks;
}

/**
 * 快速走法里第一步写错（D70）：补上这个词的第二步（排在本组最后）与第三步（排在所有学词任务最后、小测之前）
 */
export function addLaterSteps(queue: PracticeTask[], position: number): PracticeTask[] {
  const task = queue[position];
  if (!task || task.kind === 'review' || task.kind === 'recognize') return queue;
  const has = (step: number) => queue.some((t, i) => i > position && t.wordIndex === task.wordIndex && t.step === step && t.kind === 'learn');
  const next = [...queue];
  // 先排第二步（本组最后），再排第三步（学词任务最后），免得第二步排到新加的第三步后面
  if (!has(2)) {
    let at = position + 1;
    for (let i = position + 1; i < next.length; i++) if (next[i].group === task.group && next[i].kind !== 'review') at = i + 1;
    next.splice(at, 0, { id: taskId('learn', task.wordIndex, 2), wordIndex: task.wordIndex, step: 2, kind: 'learn', group: task.group });
  }
  if (!has(3)) {
    const quiz = next.findIndex((t, i) => i > position && t.kind === 'review');
    const at = quiz === -1 ? next.length : quiz;
    next.splice(at, 0, { id: taskId('learn', task.wordIndex, 3), wordIndex: task.wordIndex, step: 3, kind: 'learn', group: task.group });
  }
  return next;
}

/** 快速走法的当轮小测（D70）：只考这次写错过的词，练到最后才追加 */
export function quizTasks(wordIndexes: number[]): PracticeTask[] {
  return wordIndexes.map((i) => ({ id: taskId('review', i, 3), wordIndex: i, step: 3 as PracticeStepNo, kind: 'review' as TaskKind, group: -1 }));
}

/** 跳过的词（「我已掌握」）：拿掉这个词后面的所有任务 */
export function dropWord(queue: PracticeTask[], position: number, wordIndex: number): PracticeTask[] {
  return queue.filter((t, i) => i <= position || t.wordIndex !== wordIndex);
}

/**
 * 答错（已纠正）后安排重考：插在 RETRY_GAP 个任务之后，且不晚于这个词的下一个任务；
 * 小测题与已达上限的不再重考，返回原队列。
 */
export function scheduleRetry(queue: PracticeTask[], position: number, retriesSoFar: number): PracticeTask[] {
  const task = queue[position];
  if (!task || task.kind === 'review' || task.kind === 'recognize' || retriesSoFar >= MAX_RETRIES) return queue;
  let insertAt = Math.min(position + 1 + RETRY_GAP, queue.length);
  const nextOfWord = queue.findIndex((t, i) => i > position && t.wordIndex === task.wordIndex);
  if (nextOfWord !== -1) insertAt = Math.min(insertAt, nextOfWord);
  const retry: PracticeTask = { ...task, id: taskId('retry', task.wordIndex, task.step), kind: 'retry' };
  return [...queue.slice(0, insertAt), retry, ...queue.slice(insertAt)];
}

/** 恢复会话：由后端的单词状态推出队列信息（下一步、小测是否做过、待重考的步骤） */
export function queueWordFromState(state: {
  isReview?: boolean;
  stepAttempts?: number[];
  stepResults?: boolean[];
  fixedSteps?: boolean[];
  retryCounts?: number[];
  reviewCorrect?: boolean | null;
  reviewMode?: 'spell' | 'recognize';
  known?: boolean;
}): QueueWord {
  const known = Boolean(state.known);
  if (state.isReview) {
    const attempted = (state.stepAttempts?.[2] ?? 0) > 0;
    const recognize = state.reviewMode === 'recognize';
    // 跳过的词（我已掌握）不再出重考
    const pendingRetry =
      !known && !recognize && attempted && !state.stepResults?.[2] && !state.fixedSteps?.[2] && (state.retryCounts?.[2] ?? 0) < MAX_RETRIES;
    return { nextStep: attempted ? 4 : 3, reviewOnly: true, reviewDone: true, pendingRetrySteps: pendingRetry ? [3] : [], ...(recognize ? { recognize } : {}), ...(known ? { known } : {}) };
  }
  const pendingRetrySteps = ([1, 2, 3] as PracticeStepNo[]).filter(step => {
    const i = step - 1;
    return (
      (state.stepAttempts?.[i] ?? 0) > 0 &&
      !state.stepResults?.[i] &&
      !state.fixedSteps?.[i] &&
      (state.retryCounts?.[i] ?? 0) < MAX_RETRIES
    );
  });
  return {
    nextStep: nextStepFromAttempts(state.stepAttempts),
    reviewDone: state.reviewCorrect === true || state.reviewCorrect === false,
    pendingRetrySteps: known ? [] : pendingRetrySteps,
    ...(known ? { known } : {}),
  };
}

/** 恢复会话（快速走法）：这次已经写错过的新词（小测要考它们） */
export function hadMistake(state: { isReview?: boolean; stepAttempts?: number[]; stepResults?: boolean[]; known?: boolean }): boolean {
  if (state.isReview || state.known) return false;
  return (state.stepAttempts ?? []).some((n, i) => n > 0 && !state.stepResults?.[i]);
}

/** 恢复会话时已经完成的练习数（各步首次作答 + 已做的小测），用于让进度接着上次显示 */
export function completedTaskCount(words: QueueWord[]): number {
  return words.reduce(
    (n, w) => n + (w.reviewOnly ? Number(w.nextStep === 4) : (w.nextStep - 1) + (w.reviewDone ? 1 : 0)),
    0
  );
}

/** 组数（按会话全部单词计，恢复时不变） */
export function groupCountOf(wordCount: number, groupSize: number = GROUP_SIZE): number {
  return Math.ceil(wordCount / groupSize);
}

/** 由后端每步作答次数推出下一步（步骤按顺序进行） */
export function nextStepFromAttempts(stepAttempts: number[] | undefined): QueueWord['nextStep'] {
  const done = (stepAttempts ?? []).filter(n => n > 0).length;
  return Math.min(done + 1, 4) as QueueWord['nextStep'];
}
