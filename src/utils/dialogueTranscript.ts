/**
 * 对话练习的对话内容（纯函数，D92）：在 AI 老师对话的转换（tutorTranscript）上做练习自己的整理——
 * - 开场消息（给 AI 的素材与目标词，〔对话练习开始〕开头）不显示；
 * - 学生每句后面附的「〔练习状态〕」（给 AI 看的）去掉；
 * - 学生点「给我提示」「结束」发的请求（〔学生点了…〕）显示成一行提示，不当成学生说的话；
 * - 练习工具（mcp__dialogue__*）不显示成步骤：它们的结果体现在词卡、卡片和小结上。
 * 标记与后端 `services::dialogue` 的 START_MARKER / STATUS_MARKER / ACTION_MARKER 一致。
 */
import { isFormOf } from '../../shared/lemma/morphy';
import { phraseSpans } from '../../shared/lemma/phrase';
import type { PiMessage, PiUserMessage } from '../types/tutor';
import type { DialogueSession, DialogueTarget, DialogueUse, DialogueVerdict } from '../types/dialogue';
import { toTurns, type TranscriptState, type ViewStep, type ViewTurn } from './tutorTranscript';

export const START_MARKER = '〔对话练习开始〕';
export const STATUS_MARKER = '〔练习状态〕';
export const ACTION_MARKER = '〔学生点了';
/** 练习工具在 pi 里的前缀 */
const DIALOGUE_TOOL = 'mcp__dialogue__';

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
  if (text.includes('「结束」')) return '你请老师收尾';
  if (text.includes('「给我提示」')) return '你请老师给点提示';
  return '你点了一个按钮';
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
    // 练习工具与跟读（ask_to_read，显示成跟读卡片）不显示成步骤
    const keep = (tool: string) => !tool.startsWith(DIALOGUE_TOOL) && tool !== 'ask_to_read';
    // 跟读做完后在对话里留一行（读了哪句 / 跳过了），卡片收起后也看得到
    const readLines = (steps: ViewStep[]) =>
      steps.filter((st) => st.tool === 'ask_to_read' && st.status !== 'running').map((st) => ({ kind: 'text' as const, key: `read-${st.id}`, text: `> ${st.label}` }));
    return {
      ...turn,
      steps: turn.steps.filter((s) => keep(s.tool)),
      items: turn.items
        .flatMap((item) => (item.kind === 'steps' ? [...readLines(item.steps), { ...item, steps: item.steps.filter((s) => keep(s.tool)) }] : [item]))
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
  for (const m of state.messages) if (m.role === 'toolResult' && m.toolName.startsWith(DIALOGUE_TOOL)) consider(recordOf(m.details));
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

/** 正在写的这句用到了哪些目标词（边打边点亮；记下以后端为准，同 `dialogue::find_use`） */
export function usedInDraft(text: string, targets: DialogueTarget[]): string[] {
  const words = wordsOf(text);
  if (words.length === 0) return [];
  return targets
    .filter((t) =>
      t.word.trim().includes(' ') || (t.forms?.length ?? 0) > 0
        ? phraseSpans(words, t.word, t.forms ?? []).length > 0
        : words.some((w) => isFormOf(w, t.word))
    )
    .map((t) => t.word);
}

const CJK = /[\u3400-\u9fff\uff00-\uffef\u3000-\u303f]/;

/**
 * 朗读老师的话：只读英文——去掉 Markdown 记号、括号里的中文提示、整行是中文的说明；没有英文时为空
 */
export function speakableText(markdown: string): string {
  return markdown
    .split('\n')
    .map((line) =>
      line
        // 括号里的中文提示：（你今天是来参观的吗？）/ (今天…)
        .replace(/[（(][^（()）]*[）)]/g, (m) => (CJK.test(m) ? ' ' : m))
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
    .join(' ')
    .trim();
}

/** AI 老师请学生读一句（ask_to_read）：提问标题的开头（与 agent/src/tools/dialogue.ts 的 READ_MARKER 一致） */
export const READ_MARKER = '〔跟读〕';

/** 这个提问是请学生读一句吗：是的话返回要读的句子 */
export function readSentence(title: string): string | null {
  return title.startsWith(READ_MARKER) ? title.slice(READ_MARKER.length).trim() : null;
}

/**
 * 跟读的结果 → 交回给 AI 老师的一句话：总分、读得不太准的词（分数最低的几个）；没评分时说明原因
 * @param score 总分（没评分为 null）
 * @param words 每个词的分数（不在词典里的不算）
 */
export function readReply(score: number | null, words: { word: string; known: boolean; score: number | null }[], unscored?: string): string {
  if (score === null) return unscored ?? '学生读了，但这次没能评分';
  const weak = words
    .filter((w) => w.known && w.score !== null && w.score < 70)
    .sort((a, b) => (a.score ?? 0) - (b.score ?? 0))
    .slice(0, 3)
    .map((w) => `${w.word} ${Math.round(w.score ?? 0)}`);
  return `总分 ${Math.round(score)}（满分 100）${weak.length > 0 ? `；读得不太准的词：${weak.join('、')}` : '；每个词都读得不错'}`;
}
