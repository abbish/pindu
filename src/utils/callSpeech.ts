/**
 * 对话练习的语音通话（纯函数，D92 第 12 点）：
 * - 老师的回答分成要朗读的英文与字幕用的中文（最后一行「中：」开头，见 prompts/agent/dialogue_practice.md）；
 * - 边生成边朗读：从还在写的英文里切出已经写完的句子；
 * - 回声判断：麦克风录到的是不是老师自己刚说的话（扬声器外放、回声消除没压干净时）；
 * - 字幕里标出学生用到的目标词。
 */
import type { DialogueUse, DialogueVerdict } from '../types/dialogue';
import { speakableText, wordsOf } from './dialogueTranscript.ts';
import type { ViewTurn } from './tutorTranscript.ts';

/** 中文字幕行的开头（与提示词一致） */
const ZH_LINE = /^\s*中\s*[:：]\s*/;

/** 老师的一段回答 → 朗读的英文（去掉 Markdown 与中文）+ 字幕的中文 */
export function splitReply(text: string): { en: string; zh: string } {
  const en: string[] = [];
  const zh: string[] = [];
  for (const line of text.split('\n')) {
    if (ZH_LINE.test(line)) zh.push(line.replace(ZH_LINE, '').trim());
    else en.push(line);
  }
  return { en: speakableText(en.join('\n')), zh: zh.filter(Boolean).join(' ') };
}

/** 句号不算句末的缩写 */
const ABBREVIATIONS = /\b(?:Mr|Mrs|Ms|Dr|St|vs|etc|e\.g|i\.e)\.$/i;

/**
 * 切成句子。`done` 为 false 时（还在写）最后一段没写完，不算：只返回已经写完的句子。
 * 很短的句子（Wow! / OK.）并到下一句一起读，少几次停顿。
 */
export function spokenSentences(en: string, done: boolean): string[] {
  const out: string[] = [];
  let start = 0;
  const re = /[.!?]+["')\]]*(?=\s|$)/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(en))) {
    const end = m.index + m[0].length;
    // 还在写、句末标点就在最后：可能是「...」或缩写后面还有字，等下一段
    if (!done && end >= en.length) break;
    const piece = en.slice(start, end).trim();
    if (!piece || ABBREVIATIONS.test(piece)) continue;
    out.push(piece);
    start = end;
  }
  if (done) {
    const rest = en.slice(start).trim();
    if (rest) out.push(rest);
  }
  // 太短的并到下一句；写完时剩下的单独成一句。
  // 结果随文字变长只往后加、前面的不变（朗读按已经读了几句接着读）
  const merged: string[] = [];
  let carry = '';
  for (const s of out) {
    const joined = carry ? `${carry} ${s}` : s;
    if (wordsOf(joined).length < 3) carry = joined;
    else {
      merged.push(joined);
      carry = '';
    }
  }
  if (carry && done) merged.push(carry);
  return merged;
}

/**
 * 录到的话是不是老师刚说的（回声）：录到的词大多出现在老师这几句里，而且有好几个词连着对得上。
 * 学生复述老师的话（跟我读）也会很像，所以只在老师正在说的时候录到的才用它判断。
 */
export function isEcho(heard: string, spoken: string): boolean {
  const said = wordsOf(heard.toLowerCase());
  if (said.length === 0) return false;
  const source = wordsOf(spoken.toLowerCase());
  if (source.length === 0) return false;
  const vocab = new Set(source);
  const inSource = said.filter((w) => vocab.has(w)).length / said.length;
  if (inSource < 0.7) return false;
  // 连着三个词（太短的话两个）在老师的话里也是连着的
  const n = Math.min(3, said.length);
  const grams = new Set<string>();
  for (let i = 0; i + n <= source.length; i += 1) grams.add(source.slice(i, i + n).join(' '));
  for (let i = 0; i + n <= said.length; i += 1) if (grams.has(said.slice(i, i + n).join(' '))) return true;
  return false;
}

/** 字幕的一段：普通文字，或学生用到的目标词（带老师的评价） */
export type SubtitlePiece = { text: string; use?: DialogueVerdict | 'used' };

/**
 * 学生的一句 → 字幕片段：标出这一句里用到的目标词（按记录里学生写下的形式找，词组按连着的几个词）。
 * @param uses 这一句（同一个 index）的用词记录
 */
export function markUses(text: string, uses: DialogueUse[]): SubtitlePiece[] {
  type Token = { text: string; start: number; end: number };
  const tokens: Token[] = [];
  const re = /[A-Za-z'’-]+/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(text))) tokens.push({ text: m[0].toLowerCase().replace(/^['’-]+|['’-]+$/g, ''), start: m.index, end: m.index + m[0].length });
  const marks: { start: number; end: number; use: DialogueVerdict | 'used' }[] = [];
  for (const u of uses) {
    const form = wordsOf(u.form.toLowerCase());
    if (form.length === 0) continue;
    for (let i = 0; i + form.length <= tokens.length; i += 1) {
      if (form.every((w, k) => tokens[i + k].text === w)) {
        const start = tokens[i].start;
        const end = tokens[i + form.length - 1].end;
        if (!marks.some((x) => x.start < end && start < x.end)) marks.push({ start, end, use: u.verdict ?? 'used' });
        break;
      }
    }
  }
  marks.sort((a, b) => a.start - b.start);
  const pieces: SubtitlePiece[] = [];
  let at = 0;
  for (const mark of marks) {
    if (mark.start > at) pieces.push({ text: text.slice(at, mark.start) });
    pieces.push({ text: text.slice(mark.start, mark.end), use: mark.use });
    at = mark.end;
  }
  if (at < text.length) pieces.push({ text: text.slice(at) });
  return pieces;
}

/** 通话时长 → 「3:05」 */
export function clock(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(s / 3600);
  const mm = Math.floor((s % 3600) / 60);
  const ss = String(s % 60).padStart(2, '0');
  return h > 0 ? `${h}:${String(mm).padStart(2, '0')}:${ss}` : `${mm}:${ss}`;
}

/** 通话时长 → 「3 分 5 秒」（结束时的弹窗） */
export function durationText(ms: number): string {
  const s = Math.max(0, Math.round(ms / 1000));
  const m = Math.floor(s / 60);
  if (m === 0) return `${s} 秒`;
  return s % 60 === 0 ? `${m} 分钟` : `${m} 分 ${s % 60} 秒`;
}

/** 字幕的一行：老师（朗读的英文 + 中文）/ 学生（识别出的话，`index` 是第几句，用来找用词记录） */
export type CallLine =
  | { key: string; who: 'teacher'; en: string; zh: string; running: boolean }
  | { key: string; who: 'student'; text: string; index: number | null };

/** 对话轮次 → 字幕行（只留说的话；系统提示、工具步骤不显示） */
export function callLines(turns: ViewTurn[]): CallLine[] {
  const lines: CallLine[] = [];
  let index = 0;
  for (const turn of turns) {
    if (turn.role === 'user') {
      if (!turn.pending) index += 1;
      lines.push({ key: turn.key, who: 'student', text: turn.text, index: turn.pending ? null : index });
    } else if (turn.role === 'agent') {
      const { en, zh } = splitReply(turnText(turn));
      if (en || turn.running) lines.push({ key: turn.key, who: 'teacher', en, zh, running: turn.running });
    }
  }
  return lines;
}

/**
 * 老师这一轮说的全部文字（几段之间夹着工具调用）。
 * 有的模型调用完记录工具后会把刚才的话原样再说一遍：和前面某段相同、或是它的开头（还在写）的段落不算，不读也不显示。
 */
export function turnText(turn: Extract<ViewTurn, { role: 'agent' }>): string {
  const kept: string[] = [];
  for (const item of turn.items) {
    if (item.kind !== 'text') continue;
    const text = item.text.trim();
    if (!text || kept.some((k) => k.startsWith(text))) continue;
    kept.push(text);
  }
  return kept.join('\n');
}
