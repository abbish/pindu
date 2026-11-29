/**
 * 对话练习的对话内容（纯函数，D92）：在 AI 老师对话的转换（tutorTranscript）上做练习自己的整理——
 * - 开场消息（给 AI 的素材与目标词，〔对话练习开始〕开头）不显示；
 * - 学生每句后面附的「〔练习状态〕」（给 AI 看的）去掉；
 * - 学生点「给我提示」「结束」发的请求（〔学生点了…〕）显示成一行提示，不当成学生说的话；
 * - 练习工具（记录、读资料；以前的练习里叫 mcp__dialogue__*）不显示成步骤：它们的结果体现在词卡、卡片和小结上。
 * 标记与后端 `services::dialogue` 的 START_MARKER / STATUS_MARKER / ACTION_MARKER 一致。
 */
import type { PiMessage, PiUserMessage } from '../types/tutor';
import type { DialogueSession, DialogueTarget, DialogueUse, DialogueVerdict } from '../types/dialogue';
import { toTurns, type TranscriptState, type ViewTurn } from './tutorTranscript';

export const START_MARKER = '〔对话练习开始〕';
export const STATUS_MARKER = '〔练习状态〕';
export const ACTION_MARKER = '〔学生点了';
/** 练习工具（与 agent/src/tools/dialogue.ts 的 DIALOGUE_PRACTICE_TOOLS 一致）；以前的练习直接用练习服务的 mcp__dialogue__*，
 * 还有已经去掉的跟读 ask_to_read */
const PRACTICE_TOOLS = new Set(['review_word_use', 'give_feedback', 'note_new_word', 'finish_practice', 'practice_status', 'read_material', 'search_material', 'ask_to_read']);
const isPracticeTool = (tool: string) => PRACTICE_TOOLS.has(tool) || tool.startsWith('mcp__dialogue__');

const userTextOf = (m: PiUserMessage): string =>
  typeof m.content === 'string'
    ? m.content
    : m.content
        .filter((b) => b.type === 'text')
        .map((b) => (b as { text: string }).text)
        .join('\n');

/** 学生的话：去掉后面附的练习状态 */
export function studentText(text: string): string {
  const at = text.indexOf(STATUS_MARKER);
  return (at >= 0 ? text.slice(0, at) : text).trim();
}

/** 按钮发的请求 → 给学生看的一行 */
export function actionNotice(text: string): string | null {
  if (!text.startsWith(ACTION_MARKER)) return null;
  if (text.includes('「结束」')) return '已请求结束练习';
  if (text.includes('「给我提示」')) return '已请求提示';
  return '已发送请求';
}

/** 消息整理成练习里要显示的样子 */
export function dialogueMessages(messages: PiMessage[]): PiMessage[] {
  const out: PiMessage[] = [];
  for (const m of messages) {
    if (m.role !== 'user') {
      out.push(m);
      continue;
    }
    const text = userTextOf(m);
    if (text.startsWith(START_MARKER)) continue;
    const notice = actionNotice(text);
    if (notice) {
      out.push({ role: 'custom', customType: 'dialogue-action', content: notice, display: true, details: { text: notice }, timestamp: m.timestamp });
      continue;
    }
    out.push({ ...m, content: studentText(text) });
  }
  return out;
}

/** 练习里显示的轮次：在 tutorTranscript 的轮次上去掉练习工具的步骤 */
export function dialogueTurns(state: TranscriptState): ViewTurn[] {
  const pendingNotice = state.pendingUser ? actionNotice(state.pendingUser.text) : null;
  const turns = toTurns({
    ...state,
    messages: dialogueMessages(state.messages),
    // 还没确认的按钮请求不显示成学生的话（确认后作为提示出现）
    pendingUser: state.pendingUser && !pendingNotice ? { ...state.pendingUser, text: studentText(state.pendingUser.text) } : null,
  });
  return turns.map((turn) => {
    if (turn.role !== 'agent') return turn;
    // 练习工具不显示成步骤
    const keep = (tool: string) => !isPracticeTool(tool);
    return {
      ...turn,
      steps: turn.steps.filter((s) => keep(s.tool)),
      items: turn.items
        .map((item) => (item.kind === 'steps' ? { ...item, steps: item.steps.filter((s) => keep(s.tool)) } : item))
        .filter((item) => item.kind !== 'steps' || item.steps.length > 0),
    };
  });
}

const recordOf = (details: unknown): DialogueSession | null => {
  const redlark = (details as { redlark?: { dialogue?: unknown } } | undefined)?.redlark;
  const record = redlark?.dialogue as DialogueSession | undefined;
  return record && typeof record === 'object' && typeof record.id === 'string' ? record : null;
};

/** 练习工具交来的最新记录（工具结果里带着更新后的练习记录）；和 `current` 比，取更新的那份 */
export function latestRecord(state: TranscriptState, current: DialogueSession | null): DialogueSession | null {
  let best = current;
  const consider = (record: DialogueSession | null) => {
    if (!record || (current && record.id !== current.id)) return;
    if (!best || record.updatedAt > best.updatedAt) best = record;
  };
  for (const m of state.messages) if (m.role === 'toolResult' && isPracticeTool(m.toolName)) consider(recordOf(m.details));
  for (const t of Object.values(state.tools)) consider(recordOf(t.details));
  return best;
}

/** 一个目标词的现状：没用上 / 用上了（还没评价）/ 用对 / 不太自然 / 用错（取最好的一次） */
export type WordState = 'unused' | 'used' | DialogueVerdict;

export function wordState(word: string, uses: DialogueUse[]): WordState {
  const mine = uses.filter((u) => u.word === word);
  if (mine.length === 0) return 'unused';
  const verdicts = mine.map((u) => u.verdict);
  if (verdicts.includes('good')) return 'good';
  if (verdicts.includes(undefined)) return 'used';
  if (verdicts.includes('awkward')) return 'awkward';
  return 'wrong';
}

/** 英文词（保留撇号与连字符），同后端 `dialogue::words_of` */
export function wordsOf(text: string): string[] {
  return text
    .split(/[^A-Za-z'’-]+/)
    .map((w) => w.replace(/^['’-]+|['’-]+$/g, ''))
    .filter(Boolean);
}

const CJK = /[\u3400-\u9fff\uff00-\uffef\u3000-\u303f]/;
const CJK_RUN = /[\u3400-\u9fff\uff00-\uffef\u3000-\u303f]+/g;

/**
 * 朗读老师的话：只读英文——去掉 Markdown 记号、括号里的中文提示、整行是中文的说明，
 * 英文行里夹的中文、〔…〕之类的标记也不读（英文语音会把它们念出来）；没有英文时为空
 */
export function speakableText(markdown: string): string {
  return markdown
    .split('\n')
    .map((line) =>
      line
        // 括号里的中文提示：（你今天是来参观的吗？）/ (今天…)
        .replace(/[（(][^（()）]*[）)]/g, (m) => (CJK.test(m) ? ' ' : m))
        // 程序的标记（〔跟读〕〔练习状态〕之类）
        .replace(/[〔【[][^〕】\]]*[〕】\]]/g, (m) => (CJK.test(m) ? ' ' : m))
        .replace(/[*_`#>~]/g, '')
        .replace(/^\s*[-•]\s+/, '')
        .replace(/\s+/g, ' ')
        .trim()
    )
    // 中文占多数的行（说明、提示）不读
    .filter((line) => {
      const letters = (line.match(/[A-Za-z]/g) ?? []).length;
      const cjk = [...line].filter((c) => CJK.test(c)).length;
      return letters > 0 && letters >= cjk;
    })
    // 英文行里夹的中文：不读
    .map((line) =>
      line
        // 全角标点换成半角（！？，。），再去掉中文
        .replace(/[！-～]/g, (c) => String.fromCharCode(c.charCodeAt(0) - 0xfee0))
        .replace(/。/g, '.')
        .replace(CJK_RUN, ' ')
        .replace(/\s+/g, ' ')
        .replace(/\s+([,.!?;:])/g, '$1')
        // 去掉中文以后留在开头的标点（「跟读：I like…」）
        .replace(/^[\s,.!?;:]+/, '')
        .trim()
    )
    .filter(Boolean)
    .join(' ')
    .trim();
}

/** 优先练的词；以前的练习没有标记，全部算（同后端 `services::dialogue::focus_of`） */
export function focusOf(targets: DialogueTarget[]): DialogueTarget[] {
  return targets.some((t) => t.focus) ? targets.filter((t) => t.focus) : targets;
}

/**
 * 小结与记录里列的词：优先练的（用没用上都列）+ 素材里别的用上了的词；素材的词很多时其余不列。
 * 返回列出的词、用上了几个（素材里全部的词）、优先练的用上几个 / 几个
 */
export function practiceWords(
  targets: DialogueTarget[],
  uses: DialogueUse[]
): { words: DialogueTarget[]; used: number; focusUsed: number; focusTotal: number } {
  const usedSet = new Set(uses.map((u) => u.word));
  const focus = focusOf(targets);
  const focusSet = new Set(focus.map((t) => t.word));
  const others = targets.filter((t) => !focusSet.has(t.word) && usedSet.has(t.word));
  return {
    words: [...focus, ...others],
    used: targets.filter((t) => usedSet.has(t.word)).length,
    focusUsed: focus.filter((t) => usedSet.has(t.word)).length,
    focusTotal: focus.length,
  };
}

/** 「用上 3 个词（优先练的 2/5）」；没有词汇的素材为空 */
export function usedText(targets: DialogueTarget[], uses: DialogueUse[]): string {
  if (targets.length === 0) return '';
  const p = practiceWords(targets, uses);
  return p.focusTotal === targets.length ? `用上 ${p.used}/${targets.length} 个词` : `用上 ${p.used} 个词（优先练的 ${p.focusUsed}/${p.focusTotal}）`;
}
